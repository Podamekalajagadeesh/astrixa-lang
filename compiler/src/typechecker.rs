use std::collections::HashMap;
use crate::types::Type;
use crate::ast::{Stmt, Expr, Pattern};
use crate::error::CompileError;

// STEP 46: Function signature for type checking
#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub params: Vec<Type>,
    pub return_type: Type,
}

pub struct TypeChecker {
    symbols: HashMap<String, Type>,
    functions: HashMap<String, FunctionSignature>,  // STEP 46: Function signatures
    errors: Vec<CompileError>,
    file: Option<String>,
}

impl TypeChecker {
    pub fn new(file: Option<String>) -> Self {
        Self {
            symbols: HashMap::new(),
            functions: HashMap::new(),  // STEP 46: Initialize function table
            errors: Vec::new(),
            file,
        }
    }

    pub fn check(&mut self, stmts: &[Stmt]) -> Result<(), Vec<CompileError>> {
        for stmt in stmts {
            self.check_stmt(stmt);
        }

        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors.clone())
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Import(_) => {
                // Imports are handled at module level, not type-checked here
            }
            Stmt::Function { name, params, return_type, body, .. } => {
                // Register function signature with provisional return type (may be inferred)
                let param_types = vec![Type::Int; params.len()]; // For V1, all params are Int
                let provisional_sig = FunctionSignature {
                    params: param_types.clone(),
                    return_type: return_type.clone(),
                };
                self.functions.insert(name.clone(), provisional_sig);
                self.symbols.insert(name.clone(), return_type.clone());

                // Register parameters as local variables
                for param in params {
                    self.symbols.insert(param.clone(), Type::Int);
                }

                // Check function body
                for inner_stmt in body {
                    self.check_stmt(inner_stmt);
                }

                // Infer function return type from return statements
                let returns = self.collect_return_types_in_body(body);
                let inferred_return = if returns.is_empty() {
                    Type::Void
                } else {
                    // Ensure all return types are consistent
                    let first = returns[0].clone();
                    let mut consistent = true;
                    for t in &returns {
                        if *t != first && *t != Type::Unknown {
                            consistent = false;
                            break;
                        }
                    }
                    if consistent { first } else {
                        self.errors.push(CompileError::type_error(
                            &format!("inconsistent return types in function '{}' (found {:?})", name, returns),
                            self.file.clone(), 0, 0,
                        ));
                        Type::Unknown
                    }
                };

                // Update function signature and symbol with inferred type
                if let Some(sig) = self.functions.get_mut(name) {
                    sig.return_type = inferred_return.clone();
                }
                self.symbols.insert(name.clone(), inferred_return);

                // Clean up parameter symbols after function
                for param in params {
                    self.symbols.remove(param);
                }
            }
            Stmt::Expression(_expr) => {
                // Check expression statement
                // For now, just validate the expression exists
            }
            Stmt::Let { name, value } => {
                // Infer the variable's type from the initializer expression
                let value_type = self.check_expr(value);
                self.symbols.insert(name.clone(), value_type);
            }
            Stmt::If { condition, then_body, else_body } => {
                // Check condition expression must be Bool or Int
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!("if condition must be Bool, got {}", Self::type_to_readable_name(&cond_type)),
                        self.file.clone(), 0, 0,
                    ));
                }
                
                // Check then body
                for stmt in then_body {
                    self.check_stmt(stmt);
                }
                
                // Check else body if present
                if let Some(body) = else_body {
                    for stmt in body {
                        self.check_stmt(stmt);
                    }
                }
            }
            Stmt::Assign { name, value } => {
                // Check that variable is already defined
                if !self.symbols.contains_key(name) {
                    self.errors.push(CompileError::type_error(
                        &format!("variable '{}' not defined", name),
                        self.file.clone(), 0, 0,
                    ));
                }
                
                // Check the value expression type is compatible
                let value_type = self.check_expr(value);
                let var_type = self.symbols.get(name).cloned().unwrap_or(Type::Unknown);
                
                if var_type != Type::Unknown && value_type != Type::Unknown && var_type != value_type {
                    self.errors.push(CompileError::type_error(
                        &format!("cannot assign {} to variable of type {}",
                            Self::type_to_readable_name(&value_type),
                            Self::type_to_readable_name(&var_type)),
                        self.file.clone(), 0, 0,
                    ));
                }
            }
            Stmt::While { condition, body } => {
                // Check condition expression must be Bool or Int
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!("while condition must be Bool, got {}", Self::type_to_readable_name(&cond_type)),
                        self.file.clone(), 0, 0,
                    ));
                }
                
                // Check loop body
                for stmt in body {
                    self.check_stmt(stmt);
                }
            }
            Stmt::Return(expr) => {
                // STEP 46: Check return expression type
                let _return_type = self.check_expr(expr);
                // Function-level inference happens in the function arm
            }
            Stmt::Panic(expr) => {
                // STEP 48: Check panic expression must be a string
                let expr_type = self.check_expr(expr);
                if expr_type != Type::String && expr_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!("panic() requires a string message, got {}", Self::type_to_readable_name(&expr_type)),
                        self.file.clone(), 0, 0,
                    ));
                }
            }
            Stmt::TryCatch { try_body, catch_var, catch_body } => {
                // Check try body
                for stmt in try_body {
                    self.check_stmt(stmt);
                }

                // If there's a catch variable, register it as a String type (panic messages are strings)
                if let Some(var_name) = catch_var {
                    self.symbols.insert(var_name.clone(), Type::String);
                }

                // Check catch body
                for stmt in catch_body {
                    self.check_stmt(stmt);
                }

                // Unregister catch variable after checking catch body
                if let Some(var_name) = catch_var {
                    self.symbols.remove(var_name);
                }
            }
        }
    }

    // Collect return types from a sequence of statements (recursively)
    fn collect_return_types_in_body(&mut self, body: &[Stmt]) -> Vec<Type> {
        let mut returns = Vec::new();
        for stmt in body {
            match stmt {
                Stmt::Return(expr) => {
                    returns.push(self.check_expr(expr));
                }
                Stmt::If { then_body, else_body, .. } => {
                    returns.extend(self.collect_return_types_in_body(then_body));
                    if let Some(else_b) = else_body {
                        returns.extend(self.collect_return_types_in_body(else_b));
                    }
                }
                Stmt::While { body: loop_body, .. } => {
                    returns.extend(self.collect_return_types_in_body(loop_body));
                }
                Stmt::TryCatch { try_body, catch_body, .. } => {
                    returns.extend(self.collect_return_types_in_body(try_body));
                    returns.extend(self.collect_return_types_in_body(catch_body));
                }
                Stmt::Function { body: inner, .. } => {
                    // Nested function: do not consider its returns for outer function
                    let _ = inner; // explicitly ignore
                }
                _ => {}
            }
        }
        returns
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        match expr {
            Expr::Number(_) => Type::Int,
            Expr::Float(_) => Type::Float,
            Expr::Bool(_) => Type::Bool,
            Expr::String(_) => Type::String,
            Expr::Identifier(name) => {
                self.symbols.get(name).cloned().unwrap_or(Type::Unknown)
            }
            Expr::Call(name, args) => {
                // STEP 46: Check function call arguments
                // Clone the signature to avoid borrowing issues
                let sig = self.functions.get(name).cloned();
                
                if let Some(sig) = sig {
                    // Check argument count
                    if args.len() != sig.params.len() {
                        self.errors.push(CompileError::type_error(
                            &format!("function '{}' expects {} arguments, got {}", name, sig.params.len(), args.len()),
                            self.file.clone(), 0, 0,
                        ));
                    }
                    
                    // Check argument types
                    for (i, arg) in args.iter().enumerate() {
                        let arg_type = self.check_expr(arg);
                        if i < sig.params.len() {
                            let expected_type = &sig.params[i];
                            if arg_type != *expected_type && arg_type != Type::Unknown {
                                self.errors.push(CompileError::type_error(
                                    &format!("argument {} of function '{}' expects {}, got {}",
                                        i, name,
                                        Self::type_to_readable_name(expected_type),
                                        Self::type_to_readable_name(&arg_type)),
                                    self.file.clone(), 0, 0,
                                ));
                            }
                        }
                    }
                    
                    sig.return_type.clone()
                } else {
                    // For stdlib or unknown functions, assume Int return type
                    Type::Int
                }
            }
            
            // Add operator: can work with Int (addition) or String (concatenation)
            Expr::Add(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);
                
                if left_type == Type::Int && right_type == Type::Int {
                    Type::Int
                } else if left_type == Type::String && right_type == Type::String {
                    Type::String
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!("cannot add {} and {} (both operands must be Int or both must be String)",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)),
                        self.file.clone(), 0, 0,
                    ));
                    Type::Unknown
                }
            }
            
            // Other arithmetic operators: require both operands to be Int
            Expr::Sub(left, right) | Expr::Mul(left, right) | 
            Expr::Div(left, right) | Expr::Mod(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);
                
                if left_type == Type::Int && right_type == Type::Int {
                    Type::Int
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!("arithmetic operator requires Int operands, got {} and {}",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)),
                        self.file.clone(), 0, 0,
                    ));
                    Type::Unknown
                }
            }
            
            // Comparison operators: require Int operands, return Bool
            Expr::Eq(left, right) | Expr::Ne(left, right) |
            Expr::Lt(left, right) | Expr::Le(left, right) |
            Expr::Gt(left, right) | Expr::Ge(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);
                
                if left_type == Type::Int && right_type == Type::Int {
                    Type::Bool
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Bool
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!("comparison operator requires Int operands, got {} and {}",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)),
                        self.file.clone(), 0, 0,
                    ));
                    Type::Bool
                }
            }
            
            Expr::ModuleCall(..) => {
                // Module calls are handled at runtime, assume Int for now
                Type::Int
            }
            Expr::Match(scrutinee, arms) => {
                let scrutinee_type = self.check_expr(scrutinee);
                let mut arm_types = Vec::new();

                for arm in arms {
                    // For Variable patterns, register the variable with scrutinee type
                    if let Pattern::Variable(name) = &arm.pattern {
                        self.symbols.insert(name.clone(), scrutinee_type.clone());
                    }

                    let arm_type = self.check_expr(&arm.body);
                    arm_types.push(arm_type);

                    // Clean up variable pattern binding
                    if let Pattern::Variable(name) = &arm.pattern {
                        self.symbols.remove(name);
                    }
                }

                // Check that all arms return the same type
                let first = arm_types.first().cloned().unwrap_or(Type::Unknown);
                let consistent = arm_types.iter().all(|t| *t == first || *t == Type::Unknown);

                if consistent {
                    first
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!("inconsistent types in match arms"),
                        self.file.clone(), 0, 0,
                    ));
                    Type::Unknown
                }
            }
        }
    }

    fn type_to_readable_name(t: &Type) -> &'static str {
        match t {
            Type::Int => "Int",
            Type::Float => "Float",
            Type::Bool => "Bool",
            Type::String => "String",
            Type::Void => "Void",
            Type::Unknown => "Unknown",
        }
    }

    pub fn get_errors(&self) -> Vec<CompileError> {
        self.errors.clone()
    }
}
