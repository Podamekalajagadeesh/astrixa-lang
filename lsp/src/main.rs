use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::sync::{oneshot, RwLock};
use tower::Service;
use tower_lsp::jsonrpc::{Request, Result};
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};
use tracing::info;

mod completion;
mod diagnostics;
mod hover;
mod symbols;

use completion::CompletionProvider;
use diagnostics::DiagnosticsEngine;
use hover::HoverProvider;
use symbols::SymbolProvider;

#[derive(Clone)]
struct AstrixaLanguageServer {
    client: Client,
    documents: Arc<RwLock<HashMap<String, String>>>,
    diagnostics: Arc<DiagnosticsEngine>,
    completion: Arc<CompletionProvider>,
    hover: Arc<HoverProvider>,
    symbols: Arc<SymbolProvider>,
}

#[tower_lsp::async_trait]
impl LanguageServer for AstrixaLanguageServer {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        info!("ASTRIXA LSP Server initializing");

        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![":".to_string(), ".".to_string()]),
                    ..Default::default()
                }),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                // Diagnostics are pushed per document on open and change, so
                // this server advertises the push path only: no pull-based
                // `textDocument/diagnostic`, and no workspace-wide sweep.
                diagnostic_provider: Some(DiagnosticServerCapabilities::Options(
                    DiagnosticOptions {
                        inter_file_dependencies: false,
                        workspace_diagnostics: false,
                        ..Default::default()
                    },
                )),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "ASTRIXA".to_string(),
                version: Some("0.1.0".to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        info!("ASTRIXA LSP Server initialized");
        self.client
            .log_message(MessageType::INFO, "ASTRIXA LSP Server started")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        info!("ASTRIXA LSP Server shutting down");
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        let text = params.text_document.text;

        info!("Document opened: {}", uri);

        // Store document
        self.documents
            .write()
            .await
            .insert(uri.clone(), text.clone());

        // Run diagnostics
        self.diagnostics.check(&uri, &text, &self.client).await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri.to_string();

        if let Some(change) = params.content_changes.first() {
            let text = match change {
                TextDocumentContentChangeEvent {
                    range: None, text, ..
                } => text.clone(),
                _ => return,
            };

            info!("Document changed: {}", uri);

            // Update document
            self.documents
                .write()
                .await
                .insert(uri.clone(), text.clone());

            // Run diagnostics on change
            self.diagnostics.check(&uri, &text, &self.client).await;
        }
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri.to_string();
        let position = params.text_document_position.position;

        let documents = self.documents.read().await;
        if let Some(text) = documents.get(&uri) {
            let completions = self.completion.get_completions(text, position).await;
            Ok(Some(CompletionResponse::Array(completions)))
        } else {
            Ok(None)
        }
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let uri = params
            .text_document_position_params
            .text_document
            .uri
            .to_string();
        let position = params.text_document_position_params.position;

        let documents = self.documents.read().await;
        if let Some(text) = documents.get(&uri) {
            Ok(self.hover.get_hover(text, position).await)
        } else {
            Ok(None)
        }
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let document_uri = params.text_document_position_params.text_document.uri;
        let key = document_uri.to_string();
        let position = params.text_document_position_params.position;

        let documents = self.documents.read().await;
        if let Some(text) = documents.get(&key) {
            let location = self
                .symbols
                .get_definition_location(text, position, &document_uri)
                .await;
            Ok(location.map(GotoDefinitionResponse::Scalar))
        } else {
            Ok(None)
        }
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let document_uri = params.text_document.uri;
        let key = document_uri.to_string();

        let documents = self.documents.read().await;
        if let Some(text) = documents.get(&key) {
            let symbols = self.symbols.get_document_symbols(text, &document_uri).await;
            Ok(Some(DocumentSymbolResponse::Flat(symbols)))
        } else {
            Ok(None)
        }
    }
}

/// Wraps the language server service to notice the `exit` notification.
///
/// `tower_lsp::Server::serve` is generic over its service, so this is all it
/// takes to see `exit` pass by. `tower-lsp` does handle that notification
/// internally - it marks the state exited, cancels pending work and stops
/// accepting requests - but `serve` does not unwind for it: the read loop
/// returns, and the response writer it is joined against never ends, because
/// the sender that would close it is only dropped when the read loop reaches
/// end-of-input. The result is that a client which sends `exit` and keeps the
/// pipe open leaves the process resident.
///
/// The specification says the server exits on that notification, so the exit is
/// made visible here and the process ends from `main`.
struct ExitWatcher<S> {
    inner: S,
    /// Taken on the first `exit` so a repeated one cannot panic.
    exit: Option<oneshot::Sender<()>>,
}

impl<S> Service<Request> for ExitWatcher<S>
where
    S: Service<Request> + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Pin<Box<S::Future>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request) -> Self::Future {
        if request.method() == "exit" {
            if let Some(exit) = self.exit.take() {
                // The receiver may already be gone if the transport ended
                // first, which is a normal shutdown rather than an error.
                let _ = exit.send(());
            }
        }
        Box::pin(self.inner.call(request))
    }
}

#[tokio::main]
async fn main() {
    // Logs must go to stderr. `tracing_subscriber::fmt()` writes to stdout by
    // default, and stdout is the JSON-RPC transport: interleaving log lines
    // into it puts `Content-Length` headers and ANSI colour codes in the middle
    // of the byte stream, so a real client cannot find the start of a message.
    // The server still ran, which is why this went unnoticed - nothing checked
    // that stdout carried protocol and nothing else.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(std::io::stderr)
        .init();

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    // The `Client` is constructed by the service builder and handed to this
    // closure, not created here: it is a handle onto the request channel that
    // the server pulls from, so a `Client` built independently would post into
    // a channel nothing is reading. `LspService::new` also returns the
    // `ClientSocket` half of that pair, which is what the transport needs to
    // push server-to-client messages back out.
    let (service, socket) = LspService::new(|client| AstrixaLanguageServer {
        client,
        documents: Arc::new(RwLock::new(HashMap::new())),
        diagnostics: Arc::new(DiagnosticsEngine::new()),
        completion: Arc::new(CompletionProvider::new()),
        hover: Arc::new(HoverProvider::new()),
        symbols: Arc::new(SymbolProvider::new()),
    });

    info!("ASTRIXA LSP starting");

    let (exit_tx, exit_rx) = oneshot::channel();
    let service = ExitWatcher {
        inner: service,
        exit: Some(exit_tx),
    };

    // Either the transport ends - the editor closed the pipe, which is a normal
    // way for a client to go away - or the client sent `exit` and the wrapper
    // above signalled it. Both end the process, and both are expected, so there
    // is no error to propagate.
    tokio::select! {
        _ = Server::new(stdin, stdout, socket).serve(service) => {}
        _ = exit_rx => {}
    }

    info!("ASTRIXA LSP stopped");

    // Exit the process directly rather than returning from `main`.
    //
    // `tokio::io::stdin()` reads on a blocking thread, and dropping the runtime
    // waits for the blocking pool: that thread is parked in `read` on the stdin
    // descriptor, and the client is not going to send anything else, so the
    // process would hang after an otherwise clean shutdown. An editor that
    // restarts the server - every configuration change does - would then
    // accumulate a stranded process per restart.
    std::process::exit(0);
}
