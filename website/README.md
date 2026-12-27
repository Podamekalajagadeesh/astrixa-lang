# ASTRIXA website

This is the source for the official static website. It is plain HTML, CSS, and
JavaScript; there is no site framework, package manager, or third-party asset
host.

## Local preview

From the repository root, serve the website directory:

```bash
python3 -m http.server 8000 --directory website
```

Open <http://127.0.0.1:8000/>. The deployment workflow also builds the existing
browser playground and copies its page and generated compiler assets to
`website/playground/` before publishing. To preview that route locally, first
run `./scripts/build_playground.sh`, then stage the same assets:

```bash
mkdir -p website/playground
cp playground/index.html website/playground/index.html
mkdir -p website/playground/static
cp -R playground/static/. website/playground/static/
```

The playground build requires the Rust `wasm32-unknown-unknown` target and a
`wasm-bindgen-cli` version matching the one pinned in `compiler/Cargo.lock`.
The website's other pages can be previewed without building it.

## Deployment

`.github/workflows/pages.yml` publishes only the `website/` directory, including
the generated playground route. It deploys on pushes to `main` and on manual
workflow dispatch. No deployment happens from a pull request.

Before the first deployment, set **Repository Settings → Pages → Build and
deployment → Source** to **GitHub Actions**. The repository currently uses
branch-based Pages; that setting must be changed for the Actions deployment
environment to publish the artifact.

The workflow uses the official GitHub Pages configure, upload, and deploy
actions. The build job has read-only repository access; the deployment job gets
only the Pages write and OIDC token permissions it needs.
