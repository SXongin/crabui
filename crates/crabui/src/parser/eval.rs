//! Library-aware program analysis, component validation, and evaluation.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::panic::{self, AssertUnwindSafe};

use crate::diagnostics::{Diagnostic, DiagnosticSource, codes};
use crate::library::{
    ValidatedAction, ValidatedComponent, ValidatedFunction, ValidatedLibrary, ValidatedProp,
};
use crate::limits::Limits;
use crate::value::{MAX_JSON_NESTING_DEPTH, Object, Value};

use super::builtins;
use super::custom::CustomFunctions;
use super::evaluated::{
    ActionCall, Binding, ComponentInstance, EvaluatedAction, EvaluatedProp, EvaluatedTree,
    InstancePath, Node,
};
use super::ops;
use super::syntax::{BinaryOp, CallTarget, Expr, Literal, StatementAst, UnaryOp};
use super::validate::{
    available_components_hint, prop_default, schema_is_enum_restricted, schema_matches,
    signature_hint, value_matches_schema,
};
use super::{HARD_EVAL_DEPTH_CEILING, StatementKind, effective_depth_limit, nesting_limit_message};

pub(super) struct Evaluation {
    pub(super) entry: Option<String>,
    pub(super) unresolved: Vec<String>,
    pub(super) orphans: Vec<String>,
    pub(super) tree: EvaluatedTree,
    pub(super) state_defaults: Object,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) runtime_program: RuntimeProgram,
    pub(super) eval_step_limit_exceeded: bool,
}

/// Shared evaluation-step budget for one runtime operation or revision.
///
/// The configured `max_eval_steps` limit is charged across every expression
/// evaluation threaded through one session operation, not reset once per
/// evaluator instance. In particular an action-plan revision shares one budget
/// across all deferred `@Set`/`@Reset` steps, event re-renders, query/mutation
/// evaluations, and post-action renders, so their combined work cannot exceed
/// the configured bound. `0` disables the configured limit.
#[derive(Debug)]
pub(crate) struct EvalBudget {
    max_eval_steps: usize,
    remaining: usize,
    exhausted: bool,
}

impl EvalBudget {
    pub(crate) fn new(limits: &Limits) -> Self {
        let max_eval_steps = limits.max_eval_steps();
        Self {
            max_eval_steps,
            remaining: max_eval_steps,
            exhausted: false,
        }
    }

    pub(crate) fn max_eval_steps(&self) -> usize {
        self.max_eval_steps
    }

    fn charge(&mut self) -> bool {
        if self.exhausted {
            return false;
        }
        if self.max_eval_steps == 0 {
            return true;
        }
        if self.remaining == 0 {
            self.exhausted = true;
            return false;
        }
        self.remaining -= 1;
        true
    }
}

/// Seed state for one runtime-aware evaluation pass.
///
/// `values` is the current `$state` store and `pristine` marks keys that
/// still hold an automatically applied default and may be recomputed from
/// declarations on this pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct EvalState {
    pub(crate) values: Object,
    pub(crate) pristine: BTreeSet<String>,
    pub(crate) query_results: BTreeMap<String, Value>,
    pub(crate) mutation_results: BTreeMap<String, Value>,
}

/// Compiled runtime action plan for one component action prop.
#[derive(Debug, Clone, Default)]
pub(crate) struct ActionPlan {
    pub(crate) steps: Vec<ActionStep>,
}

impl ActionPlan {
    fn empty() -> Self {
        Self { steps: Vec::new() }
    }

    fn single(step: ActionStep) -> Self {
        Self { steps: vec![step] }
    }
}

/// One compiled runtime action step in execution order.
#[derive(Debug, Clone)]
pub(crate) enum ActionStep {
    Set(SetStep),
    Reset(ResetStep),
    Run {
        target: String,
    },
    ContinueConversation {
        message: String,
        context: Option<Value>,
    },
    OpenUrl {
        url: String,
    },
    CustomAction {
        name: String,
        params: Object,
    },
}

/// Compiled `@Set` step retaining its value expression for runtime evaluation.
#[derive(Debug, Clone)]
pub(crate) struct SetStep {
    target: String,
    value: Box<Expr>,
    loop_bindings: Vec<(String, Node)>,
    statement_id: String,
    error_path: String,
}

impl SetStep {
    /// State variable name this step writes.
    pub(crate) fn target(&self) -> &str {
        &self.target
    }
}

/// Compiled `@Reset` step retaining declared default expressions.
#[derive(Debug, Clone)]
pub(crate) struct ResetStep {
    targets: Vec<ResetTarget>,
    loop_bindings: Vec<(String, Node)>,
}

#[derive(Debug, Clone)]
struct ResetTarget {
    name: String,
    default: Option<Box<Expr>>,
    statement_id: String,
    error_path: String,
}

/// Evaluation result of one `@Set` value expression.
#[derive(Debug, Clone)]
pub(crate) struct ExprEvaluation {
    pub(crate) value: Value,
    pub(crate) state: EvalState,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) limit_exceeded: bool,
    pub(crate) unresolved: bool,
}

/// Evaluation result of one `@Reset` step's declared defaults.
#[derive(Debug, Clone)]
pub(crate) struct ResetEvaluation {
    pub(crate) values: Vec<(String, Value)>,
    pub(crate) state: EvalState,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) limit_exceeded: bool,
}

/// Crate-private compiled action plans and statement ASTs retained by a
/// rendered program for runtime action execution.
#[derive(Debug, Clone, Default)]
pub(crate) struct RuntimeProgram {
    statements: Vec<StatementAst>,
    plans: BTreeMap<(String, String), ActionPlan>,
    queries: Vec<QueryStatement>,
    mutations: Vec<MutationStatement>,
}

/// Compiled query statement metadata retained for the runtime lifecycle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct QueryStatement {
    name: String,
    tool: Option<Expr>,
    args: Option<Expr>,
    defaults: Option<Expr>,
    refresh: Option<Expr>,
    dependencies: Vec<String>,
}

impl QueryStatement {
    /// Query statement identifier.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Literal `$variables` written directly in the query arguments.
    pub(crate) fn dependencies(&self) -> &[String] {
        &self.dependencies
    }

    /// Compares tool, arguments, and refresh definitions ignoring source spans.
    pub(crate) fn same_definition(&self, other: &Self) -> bool {
        self.name == other.name
            && optional_expr_equivalent(self.tool.as_ref(), other.tool.as_ref())
            && optional_expr_equivalent(self.args.as_ref(), other.args.as_ref())
            && optional_expr_equivalent(self.refresh.as_ref(), other.refresh.as_ref())
    }
}

/// Compiled mutation statement metadata retained for the runtime lifecycle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MutationStatement {
    name: String,
    tool: Option<Expr>,
    args: Option<Expr>,
}

impl MutationStatement {
    /// Mutation statement identifier.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Compares tool and arguments definitions ignoring source spans.
    pub(crate) fn same_definition(&self, other: &Self) -> bool {
        self.name == other.name
            && optional_expr_equivalent(self.tool.as_ref(), other.tool.as_ref())
            && optional_expr_equivalent(self.args.as_ref(), other.args.as_ref())
    }
}

impl RuntimeProgram {
    /// Looks up the compiled plan for a component instance path and prop.
    pub(crate) fn action_plan(&self, component_path: &str, prop: &str) -> Option<&ActionPlan> {
        self.plans
            .get(&(component_path.to_owned(), prop.to_owned()))
    }

    /// Query statements in deterministic effective source order.
    pub(crate) fn queries(&self) -> &[QueryStatement] {
        &self.queries
    }

    /// Mutation statements in deterministic effective source order.
    pub(crate) fn mutations(&self) -> &[MutationStatement] {
        &self.mutations
    }

    /// Evaluates a mutation statement's tool-name expression against `seed`.
    pub(crate) fn evaluate_mutation_tool(
        &self,
        mutation: &MutationStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_statement_expr(
            mutation.tool.as_ref(),
            mutation.name(),
            seed,
            library,
            functions,
            limits,
            budget,
            "/0",
        )
    }

    /// Evaluates a mutation statement's argument expression against `seed`.
    pub(crate) fn evaluate_mutation_arguments(
        &self,
        mutation: &MutationStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_statement_expr(
            mutation.args.as_ref(),
            mutation.name(),
            seed,
            library,
            functions,
            limits,
            budget,
            "/1",
        )
    }

    /// Evaluates a query statement's tool-name expression against `seed`.
    pub(crate) fn evaluate_query_tool(
        &self,
        query: &QueryStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_query_expr(
            query.tool.as_ref(),
            query,
            seed,
            library,
            functions,
            limits,
            budget,
            "/0",
        )
    }

    /// Evaluates a query statement's argument expression against `seed`.
    pub(crate) fn evaluate_query_arguments(
        &self,
        query: &QueryStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_query_expr(
            query.args.as_ref(),
            query,
            seed,
            library,
            functions,
            limits,
            budget,
            "/1",
        )
    }

    /// Evaluates a query statement's defaults expression against `seed`.
    pub(crate) fn evaluate_query_defaults(
        &self,
        query: &QueryStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_query_expr(
            query.defaults.as_ref(),
            query,
            seed,
            library,
            functions,
            limits,
            budget,
            "/2",
        )
    }

    /// Evaluates a query statement's refresh-interval expression against
    /// `seed`.
    pub(crate) fn evaluate_query_refresh(
        &self,
        query: &QueryStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_query_expr(
            query.refresh.as_ref(),
            query,
            seed,
            library,
            functions,
            limits,
            budget,
            "/3",
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_query_expr(
        &self,
        expr: Option<&Expr>,
        query: &QueryStatement,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
        error_path: &str,
    ) -> ExprEvaluation {
        self.evaluate_statement_expr(
            expr,
            query.name(),
            seed,
            library,
            functions,
            limits,
            budget,
            error_path,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_statement_expr(
        &self,
        expr: Option<&Expr>,
        statement_id: &str,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
        error_path: &str,
    ) -> ExprEvaluation {
        let Some(expr) = expr else {
            return ExprEvaluation {
                value: Value::Null,
                state: seed.clone(),
                diagnostics: Vec::new(),
                limit_exceeded: false,
                unresolved: false,
            };
        };
        self.evaluate_expr(
            expr,
            seed,
            &[],
            library,
            functions,
            limits,
            budget,
            statement_id,
            error_path,
        )
    }

    /// Evaluates a compiled `@Set` step's value expression against `seed`.
    pub(crate) fn evaluate_set(
        &self,
        step: &SetStep,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ExprEvaluation {
        self.evaluate_expr(
            &step.value,
            seed,
            &step.loop_bindings,
            library,
            functions,
            limits,
            budget,
            &step.statement_id,
            &step.error_path,
        )
    }

    /// Evaluates a compiled `@Reset` step's declared defaults against `seed`.
    pub(crate) fn evaluate_reset(
        &self,
        step: &ResetStep,
        seed: &EvalState,
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
    ) -> ResetEvaluation {
        let mut state = seed.clone();
        let mut values = Vec::with_capacity(step.targets.len());
        let mut diagnostics = Vec::new();
        let mut limit_exceeded = false;
        for target in &step.targets {
            let value = match &target.default {
                Some(expr) => {
                    let evaluation = self.evaluate_expr(
                        expr,
                        &state,
                        &step.loop_bindings,
                        library,
                        functions,
                        limits,
                        budget,
                        &target.statement_id,
                        &target.error_path,
                    );
                    diagnostics.extend(evaluation.diagnostics);
                    if evaluation.limit_exceeded {
                        limit_exceeded = true;
                        break;
                    }
                    state = evaluation.state;
                    evaluation.value
                }
                None => Value::Null,
            };
            values.push((target.name.clone(), value));
        }
        ResetEvaluation {
            values,
            state,
            diagnostics,
            limit_exceeded,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_expr(
        &self,
        expr: &Expr,
        seed: &EvalState,
        loop_bindings: &[(String, Node)],
        library: &ValidatedLibrary,
        functions: &CustomFunctions,
        limits: &Limits,
        budget: &mut EvalBudget,
        statement_id: &str,
        error_path: &str,
    ) -> ExprEvaluation {
        let asts: Vec<&StatementAst> = self.statements.iter().collect();
        let mut last: HashMap<&str, usize> = HashMap::new();
        for (index, ast) in asts.iter().enumerate() {
            last.insert(ast.name.as_str(), index);
        }
        let statement_index = last.get(statement_id).copied().unwrap_or(0);
        let max_eval_steps = budget.max_eval_steps();
        let mut evaluator = Evaluator {
            asts: &asts,
            last,
            library,
            functions,
            state: seed.values.clone(),
            pristine: seed.pristine.clone(),
            query_results: seed.query_results.clone(),
            mutation_results: seed.mutation_results.clone(),
            unresolved: Vec::new(),
            unresolved_set: HashSet::new(),
            active: Vec::new(),
            active_set: HashSet::new(),
            diagnostics: Vec::new(),
            max_traversal_depth: limits.max_nesting_depth(),
            eval_depth: 0,
            reported_limit: HashSet::new(),
            loop_bindings: loop_bindings.to_vec(),
            origins: BTreeMap::new(),
            budget,
            step_exceeded: false,
            streaming: false,
            pending_index: None,
            action_plans: BTreeMap::new(),
        };
        let ctx = EvalContext {
            statement_id: statement_id.to_owned(),
            statement_index,
            instance_path: None,
            error_path: error_path.to_owned(),
            at_statement_root: false,
        };
        let result = evaluator.eval_expr(expr, &ctx);
        let limit_exceeded = evaluator.step_exceeded;
        let unresolved = result.unresolved;
        let value = if limit_exceeded {
            Value::Null
        } else {
            result.node.to_plain_value().unwrap_or(Value::Null)
        };
        let mut diagnostics = std::mem::take(&mut evaluator.diagnostics);
        if limit_exceeded {
            diagnostics.push(Diagnostic::new(
                DiagnosticSource::Runtime,
                codes::LIMIT_EXCEEDED,
                format!("evaluation exceeds limit of {max_eval_steps} steps"),
            ));
        }
        ExprEvaluation {
            value,
            state: EvalState {
                values: evaluator.state,
                pristine: evaluator.pristine,
                query_results: evaluator.query_results,
                mutation_results: evaluator.mutation_results,
            },
            diagnostics,
            limit_exceeded,
            unresolved,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AnalysisStage {
    Batch,
    Streaming { pending_index: Option<usize> },
}

impl AnalysisStage {
    fn pending_index(self) -> Option<usize> {
        match self {
            Self::Batch => None,
            Self::Streaming { pending_index } => pending_index,
        }
    }

    fn is_streaming(self) -> bool {
        matches!(self, Self::Streaming { .. })
    }
}

pub(super) fn analyze_staged<'a>(
    asts: &'a [&'a StatementAst],
    library: &ValidatedLibrary,
    functions: &CustomFunctions,
    max_nesting_depth: usize,
    budget: &mut EvalBudget,
    stage: AnalysisStage,
    seed: &EvalState,
) -> Evaluation {
    let max_eval_steps = budget.max_eval_steps();
    let streaming = stage.is_streaming();
    let initial_state = seed.values.clone();
    let mut last: HashMap<&str, usize> = HashMap::new();
    for (index, ast) in asts.iter().enumerate() {
        last.insert(ast.name.as_str(), index);
    }

    let mut evaluator = Evaluator {
        asts,
        last,
        library,
        functions,
        state: seed.values.clone(),
        pristine: seed.pristine.clone(),
        query_results: seed.query_results.clone(),
        mutation_results: seed.mutation_results.clone(),
        unresolved: Vec::new(),
        unresolved_set: HashSet::new(),
        active: Vec::new(),
        active_set: HashSet::new(),
        diagnostics: Vec::new(),
        max_traversal_depth: max_nesting_depth,
        eval_depth: 0,
        reported_limit: HashSet::new(),
        loop_bindings: Vec::new(),
        origins: BTreeMap::new(),
        budget,
        step_exceeded: false,
        streaming,
        pending_index: stage.pending_index(),
        action_plans: BTreeMap::new(),
    };

    evaluator.collect_static_unresolved();

    // Streaming previews recompute pristine defaults from the whole current
    // source on every pass so partial pending identifiers cannot leak state
    // keys into the final Ready snapshot; non-pristine user state stays fixed.
    if streaming {
        let pristine_keys: Vec<String> = evaluator.pristine.iter().cloned().collect();
        for key in pristine_keys {
            evaluator.state.remove(&key);
        }
        evaluator.pristine.clear();
    }

    // Declared pristine keys are recomputed from scratch on every pass so a
    // new or completed default is evaluated in source order like a batch
    // parse, while non-pristine user state and keys whose declarations were
    // removed stay in the store.
    for (index, ast) in asts.iter().enumerate() {
        if evaluator.last.get(ast.name.as_str()) != Some(&index) {
            continue;
        }
        if ast.kind == StatementKind::State && evaluator.pristine.contains(&ast.name) {
            evaluator.state.remove(&ast.name);
        }
    }
    for (index, ast) in asts.iter().enumerate() {
        if evaluator.last.get(ast.name.as_str()) != Some(&index) {
            continue;
        }
        if ast.kind == StatementKind::State {
            evaluator.ensure_state_default(&ast.name);
        }
    }
    for (index, ast) in asts.iter().enumerate() {
        if evaluator.last.get(ast.name.as_str()) != Some(&index) {
            continue;
        }
        if ast.kind == StatementKind::State {
            let ctx = EvalContext::for_statement(&ast.name, index, None);
            let result = evaluator.eval_expr(&ast.expr, &ctx);
            if evaluator.step_exceeded {
                break;
            }
            let value = result.node.to_plain_value().unwrap_or(Value::Null);
            evaluator.apply_state_default(&ast.name, value);
        }
    }
    if evaluator.step_exceeded {
        return eval_step_failure(max_eval_steps, initial_state);
    }

    let mut fallback = false;
    let entry = if evaluator.last.contains_key("root") {
        Some("root".to_owned())
    } else {
        let root_component = library.root();
        let found = asts.iter().enumerate().find_map(|(index, ast)| {
            if ast.kind != StatementKind::Value {
                return None;
            }
            if evaluator.last.get(ast.name.as_str()) != Some(&index) {
                return None;
            }
            let root_component = root_component?;
            if is_root_component_call(&ast.expr, root_component) {
                Some(ast.name.clone())
            } else {
                None
            }
        });
        fallback = found.is_some();
        found
    };

    let mut tree = EvaluatedTree::default();
    if let Some(entry_name) = &entry {
        let result = evaluator.eval_entry(entry_name);
        if evaluator.step_exceeded {
            return eval_step_failure(max_eval_steps, initial_state);
        }
        if matches!(result.node, Node::Component(_)) && !result.absent {
            let origins = std::mem::take(&mut evaluator.origins);
            tree = EvaluatedTree::new(Some(result.node), origins);
            if fallback && !streaming {
                evaluator
                    .diagnostics
                    .push(no_root_diagnostic(true, DiagnosticSource::Parser));
            }
        } else {
            let source = if entry_name == "root" {
                DiagnosticSource::Runtime
            } else {
                DiagnosticSource::Parser
            };
            if !streaming {
                evaluator
                    .diagnostics
                    .push(no_root_diagnostic(false, source));
            }
        }
    } else if !streaming {
        evaluator
            .diagnostics
            .push(no_root_diagnostic(false, DiagnosticSource::Parser));
    }

    let orphans = if let Some(entry_name) = &entry {
        evaluator.compute_orphans(entry_name)
    } else {
        Vec::new()
    };

    let mut diagnostics = std::mem::take(&mut evaluator.diagnostics);
    let last = &evaluator.last;
    diagnostics.sort_by(|left, right| {
        let left_index = left
            .statement_id()
            .and_then(|id| last.get(id))
            .copied()
            .unwrap_or(usize::MAX);
        let right_index = right
            .statement_id()
            .and_then(|id| last.get(id))
            .copied()
            .unwrap_or(usize::MAX);
        left_index
            .cmp(&right_index)
            .then_with(|| left.path().unwrap_or("").cmp(right.path().unwrap_or("")))
            .then_with(|| left.code().cmp(right.code()))
    });

    let mut statements = Vec::new();
    for (index, ast) in asts.iter().enumerate() {
        if evaluator.last.get(ast.name.as_str()) == Some(&index) {
            statements.push((*ast).clone());
        }
    }
    let queries = statements
        .iter()
        .filter_map(query_statement_from_ast)
        .collect();
    let mutations = statements
        .iter()
        .filter_map(mutation_statement_from_ast)
        .collect();
    let runtime_program = RuntimeProgram {
        statements,
        plans: std::mem::take(&mut evaluator.action_plans),
        queries,
        mutations,
    };
    Evaluation {
        entry,
        unresolved: evaluator.unresolved,
        orphans,
        tree,
        state_defaults: evaluator.state,
        diagnostics,
        runtime_program,
        eval_step_limit_exceeded: false,
    }
}

fn no_root_diagnostic(non_fatal: bool, source: DiagnosticSource) -> Diagnostic {
    let diagnostic = Diagnostic::new(
        source,
        codes::NO_ROOT,
        if non_fatal {
            "no root statement; using the fallback root component"
        } else {
            "no renderable entry statement"
        },
    );
    if non_fatal {
        diagnostic.with_warning()
    } else {
        diagnostic
    }
}

fn is_root_component_call(expr: &Expr, root_component: &str) -> bool {
    match expr {
        Expr::Call {
            target: CallTarget::Component(name),
            ..
        } => name == root_component,
        Expr::Group(inner) => is_root_component_call(inner, root_component),
        _ => false,
    }
}

/// Expression provenance used to model ECMAScript object identity without
/// exposing identity in the public value model.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ValueIdentity {
    Statement(String),
    State(String),
    LoopBinding(usize),
    Property {
        base: Box<ValueIdentity>,
        key: PropertyKey,
    },
}

/// Normalized property key for an identity access path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PropertyKey {
    Scalar(String),
    Identity(Box<ValueIdentity>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticStage {
    Immediate,
    Deferred,
}

struct EvalResult {
    node: Node,
    unresolved: bool,
    absent: bool,
    unknown_component: bool,
    plan: Option<ActionPlan>,
}

#[derive(Clone)]
struct EvalContext {
    statement_id: String,
    statement_index: usize,
    instance_path: Option<String>,
    error_path: String,
    at_statement_root: bool,
}

impl EvalContext {
    fn for_statement(name: &str, index: usize, instance_path: Option<String>) -> Self {
        Self {
            statement_id: name.to_owned(),
            statement_index: index,
            instance_path: instance_path.or_else(|| Some(name.to_owned())),
            error_path: String::new(),
            at_statement_root: true,
        }
    }

    fn with_prop(&self, prop: &str) -> Self {
        let mut error_path = self.error_path.clone();
        error_path.push('/');
        error_path.push_str(&escape_pointer_segment(prop));
        let instance_path = self
            .instance_path
            .as_ref()
            .map(|base| format!("{base}.{}", escape_instance_path_prop(prop)));
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path,
            error_path,
            at_statement_root: false,
        }
    }

    fn with_array_element(&self, index: usize) -> Self {
        let mut error_path = self.error_path.clone();
        error_path.push('/');
        error_path.push_str(&index.to_string());
        let instance_path = self
            .instance_path
            .as_ref()
            .map(|base| format!("{base}[{index}]"));
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path,
            error_path,
            at_statement_root: false,
        }
    }

    fn with_object_entry(&self, index: usize) -> Self {
        let instance_path = self
            .instance_path
            .as_ref()
            .map(|base| format!("{base}.entries[{index}]"));
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path,
            error_path: self.error_path.clone(),
            at_statement_root: false,
        }
    }

    fn with_argument(&self, index: usize) -> Self {
        let instance_path = self
            .instance_path
            .as_ref()
            .map(|base| format!("{base}.args[{index}]"));
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path,
            error_path: self.error_path.clone(),
            at_statement_root: false,
        }
    }

    fn with_parameter(&self, index: usize, segment: &str) -> Self {
        let mut error_path = self.error_path.clone();
        error_path.push('/');
        error_path.push_str(&escape_pointer_segment(segment));
        let instance_path = self
            .instance_path
            .as_ref()
            .map(|base| format!("{base}.args[{index}]"));
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path,
            error_path,
            at_statement_root: false,
        }
    }

    fn with_error_array_element(&self, index: usize) -> Self {
        let mut error_path = self.error_path.clone();
        error_path.push('/');
        error_path.push_str(&index.to_string());
        Self {
            statement_id: self.statement_id.clone(),
            statement_index: self.statement_index,
            instance_path: self.instance_path.clone(),
            error_path,
            at_statement_root: false,
        }
    }

    fn for_referenced_statement(&self, name: &str, index: usize) -> Self {
        Self {
            statement_id: name.to_owned(),
            statement_index: index,
            instance_path: self.instance_path.clone(),
            error_path: String::new(),
            at_statement_root: true,
        }
    }
}

fn escape_pointer_segment(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

fn escape_instance_path_prop(prop: &str) -> String {
    let mut escaped = String::with_capacity(prop.len());
    for character in prop.chars() {
        match character {
            '%' => escaped.push_str("%25"),
            '.' => escaped.push_str("%2E"),
            '[' => escaped.push_str("%5B"),
            ']' => escaped.push_str("%5D"),
            other => escaped.push(other),
        }
    }
    escaped
}

enum ComponentPropsOutcome {
    Keep(Vec<EvaluatedProp>),
    Drop,
    StepExceeded,
}

enum PropResolution {
    Keep(Node),
    Omit,
    DropComponent,
}

enum FunctionArgResolution {
    Keep(Value),
    Omit,
    Fail,
}

fn eval_step_failure(limit: usize, state_defaults: Object) -> Evaluation {
    Evaluation {
        entry: None,
        unresolved: Vec::new(),
        orphans: Vec::new(),
        tree: EvaluatedTree::default(),
        state_defaults,
        diagnostics: vec![Diagnostic::new(
            DiagnosticSource::Parser,
            codes::LIMIT_EXCEEDED,
            format!("evaluation exceeds limit of {limit} steps"),
        )],
        runtime_program: RuntimeProgram::default(),
        eval_step_limit_exceeded: true,
    }
}

struct Evaluator<'a> {
    asts: &'a [&'a StatementAst],
    last: HashMap<&'a str, usize>,
    library: &'a ValidatedLibrary,
    functions: &'a CustomFunctions,
    state: Object,
    pristine: BTreeSet<String>,
    query_results: BTreeMap<String, Value>,
    mutation_results: BTreeMap<String, Value>,
    unresolved: Vec<String>,
    unresolved_set: HashSet<String>,
    active: Vec<String>,
    active_set: HashSet<String>,
    diagnostics: Vec<Diagnostic>,
    max_traversal_depth: usize,
    eval_depth: usize,
    reported_limit: HashSet<String>,
    loop_bindings: Vec<(String, Node)>,
    origins: BTreeMap<String, String>,
    budget: &'a mut EvalBudget,
    step_exceeded: bool,
    streaming: bool,
    pending_index: Option<usize>,
    action_plans: BTreeMap<(String, String), ActionPlan>,
}

impl Evaluator<'_> {
    fn push_unresolved(&mut self, name: &str) {
        if self.unresolved_set.insert(name.to_owned()) {
            self.unresolved.push(name.to_owned());
        }
    }

    fn ensure_state_default(&mut self, name: &str) {
        if !self.state.contains_key(name) {
            self.state.insert(name.to_owned(), Value::Null);
            self.pristine.insert(name.to_owned());
        }
    }

    fn apply_state_default(&mut self, name: &str, value: Value) {
        if !self.state.contains_key(name) || self.pristine.contains(name) {
            self.state.insert(name.to_owned(), value);
            self.pristine.insert(name.to_owned());
        }
    }

    fn state_default_expr(&self, name: &str) -> Option<Expr> {
        let &index = self.last.get(name)?;
        let ast = *self.asts.get(index)?;
        if ast.kind != StatementKind::State {
            return None;
        }
        Some(ast.expr.clone())
    }

    fn collect_static_unresolved(&mut self) {
        let mut references = Vec::new();
        for (index, ast) in self.asts.iter().enumerate() {
            if self.last.get(ast.name.as_str()) != Some(&index) {
                continue;
            }
            collect_expr_references(&ast.expr, &mut references);
        }
        for name in references {
            if name.starts_with('$') {
                continue;
            }
            if !self.last.contains_key(name.as_str()) {
                self.push_unresolved(&name);
            }
        }
    }

    fn push_diagnostic(&mut self, ctx: &EvalContext, diagnostic: Diagnostic) {
        self.push_diagnostic_staged(ctx, diagnostic, DiagnosticStage::Immediate);
    }

    fn push_deferred_diagnostic(&mut self, ctx: &EvalContext, diagnostic: Diagnostic) {
        self.push_diagnostic_staged(ctx, diagnostic, DiagnosticStage::Deferred);
    }

    fn push_diagnostic_staged(
        &mut self,
        ctx: &EvalContext,
        diagnostic: Diagnostic,
        stage: DiagnosticStage,
    ) {
        if self.streaming {
            if self.pending_index == Some(ctx.statement_index) {
                return;
            }
            if stage == DiagnosticStage::Deferred {
                return;
            }
        }
        let diagnostic = if diagnostic.statement_id().is_some() {
            diagnostic
        } else {
            diagnostic.with_statement_id(ctx.statement_id.clone())
        };
        self.diagnostics.push(diagnostic);
    }

    fn suppress_limit_for_statement(&self, statement_id: &str) -> bool {
        if !self.streaming {
            return false;
        }
        let Some(pending_index) = self.pending_index else {
            return false;
        };
        self.asts
            .get(pending_index)
            .is_some_and(|ast| ast.name == statement_id)
    }

    fn eval_entry(&mut self, entry: &str) -> EvalResult {
        let Some(&index) = self.last.get(entry) else {
            self.push_unresolved(entry);
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        };
        let expr = self.asts[index].expr.clone();
        let ctx = EvalContext::for_statement(entry, index, Some(entry.to_owned()));
        self.push_active(entry);
        let result = self.eval_expr(&expr, &ctx);
        self.pop_active(entry);
        result
    }

    fn push_active(&mut self, name: &str) {
        self.active.push(name.to_owned());
        self.active_set.insert(name.to_owned());
    }

    fn pop_active(&mut self, name: &str) {
        self.active.pop();
        self.active_set.remove(name);
    }

    #[inline(never)]
    fn eval_statement_reference(
        &mut self,
        name: &str,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        let Some(&index) = self.last.get(name) else {
            self.push_unresolved(name);
            return unresolved_null_result();
        };
        if self.asts[index].kind == StatementKind::Query {
            if let Some(result) = self.query_results.get(name).cloned() {
                return resolved_result(Node::Value(result));
            }
            return self.eval_query_default(name, index, ctx, value_position);
        }
        if self.asts[index].kind == StatementKind::Mutation {
            let value = self
                .mutation_results
                .get(name)
                .cloned()
                .unwrap_or_else(mutation_default_value);
            return resolved_result(Node::Value(value));
        }
        if self.active.len() >= self.traversal_depth_limit() {
            return self.reject_reference_limit(name);
        }
        let expr = self.asts[index].expr.clone();
        let ref_ctx = ctx.for_referenced_statement(name, index);
        self.push_active(name);
        let saved_bindings = std::mem::take(&mut self.loop_bindings);
        let result = self.eval_expr_positioned(&expr, &ref_ctx, value_position);
        self.loop_bindings = saved_bindings;
        self.pop_active(name);
        result
    }

    #[inline(never)]
    fn reject_reference_limit(&mut self, statement_id: &str) -> EvalResult {
        self.report_reference_limit(statement_id);
        EvalResult {
            node: Node::Value(Value::Null),
            unresolved: true,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    fn eval_query_default(
        &mut self,
        name: &str,
        index: usize,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        let expr = self.asts[index].expr.clone();
        let Some(defaults) = query_default_expr(&expr) else {
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: false,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        };
        if self.active_set.contains(name) {
            self.push_unresolved(name);
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        if self.active.len() >= self.traversal_depth_limit() {
            self.report_reference_limit(name);
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        let ref_ctx = ctx.for_referenced_statement(name, index);
        self.push_active(name);
        let saved_bindings = std::mem::take(&mut self.loop_bindings);
        let result = self.eval_expr_positioned(defaults, &ref_ctx, value_position);
        self.loop_bindings = saved_bindings;
        self.pop_active(name);
        result
    }

    fn traversal_depth_limit(&self) -> usize {
        effective_depth_limit(self.max_traversal_depth)
    }

    fn report_limit(&mut self, statement_id: &str, kind: &str, message: String) {
        if self.suppress_limit_for_statement(statement_id) {
            return;
        }
        if !self.reported_limit.insert(format!("{kind}:{statement_id}")) {
            return;
        }
        self.diagnostics.push(
            Diagnostic::new(DiagnosticSource::Parser, codes::LIMIT_EXCEEDED, message)
                .with_statement_id(statement_id.to_owned()),
        );
    }

    fn report_reference_limit(&mut self, statement_id: &str) {
        let message =
            nesting_limit_message(self.max_traversal_depth, "statement reference nesting");
        self.report_limit(statement_id, "reference", message);
    }

    fn charge_step(&mut self) -> bool {
        if self.step_exceeded {
            return false;
        }
        if !self.budget.charge() {
            self.step_exceeded = true;
            return false;
        }
        true
    }

    fn eval_expr(&mut self, expr: &Expr, ctx: &EvalContext) -> EvalResult {
        self.eval_expr_positioned(expr, ctx, false)
    }

    #[inline(never)]
    fn eval_expr_positioned(
        &mut self,
        expr: &Expr,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        if !self.charge_step() {
            return step_exceeded_action();
        }
        if self.eval_depth >= HARD_EVAL_DEPTH_CEILING {
            return self.reject_eval_depth_limit(ctx);
        }
        self.eval_depth += 1;
        let result = self.eval_expr_inner(expr, ctx, value_position);
        self.eval_depth -= 1;
        result
    }

    #[inline(never)]
    fn reject_eval_depth_limit(&mut self, ctx: &EvalContext) -> EvalResult {
        let statement_id = ctx.statement_id.clone();
        self.report_limit(
            &statement_id,
            "evaluation",
            format!("evaluation nesting exceeds stack-safety ceiling of {HARD_EVAL_DEPTH_CEILING}"),
        );
        EvalResult {
            node: Node::Value(Value::Null),
            unresolved: true,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_expr_inner(
        &mut self,
        expr: &Expr,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        match expr {
            Expr::Literal(literal) => literal_result(literal),
            Expr::Reference { name, .. } => self.eval_reference_expr(name, ctx, value_position),
            Expr::Binding { name, value } => self.eval_binding_expr(name, value),
            Expr::Array(items) => self.eval_array(items, ctx),
            Expr::Object(entries) => self.eval_object_expr(entries, ctx),
            Expr::Call { target, args, .. } => self.eval_call(target, args, ctx, value_position),
            Expr::Group(inner) => self.eval_expr_positioned(inner, ctx, value_position),
            Expr::Unary { op, expr } => self.eval_unary_expr(*op, expr, ctx),
            Expr::Binary {
                op, left, right, ..
            } => self.eval_binary_expr(*op, left, right, ctx),
            Expr::Ternary {
                condition,
                then_branch,
                else_branch,
            } => self.eval_ternary_expr(condition, then_branch, else_branch, ctx),
            Expr::Member { object, field } => self.eval_member_expr(object, field, ctx),
            Expr::Index { object, index } => self.eval_index_expr(object, index, ctx),
        }
    }

    #[inline(never)]
    fn eval_reference_expr(
        &mut self,
        name: &str,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        if let Some(node) = self.lookup_loop_binding(name) {
            return resolved_result(node.clone());
        }
        if let Some(state_name) = name.strip_prefix('$') {
            return self.eval_state_reference(state_name);
        }
        if self.active_set.contains(name) {
            self.push_unresolved(name);
            return unresolved_null_result();
        }
        self.eval_statement_reference(name, ctx, value_position)
    }

    #[inline(never)]
    fn eval_state_reference(&mut self, state_name: &str) -> EvalResult {
        let key = format!("${state_name}");
        if !self.state.contains_key(&key) {
            self.state.insert(key.clone(), Value::Null);
            self.pristine.insert(key.clone());
        }
        let value = self.state.get(&key).cloned().unwrap_or(Value::Null);
        resolved_result(Node::Value(value))
    }

    #[inline(never)]
    fn eval_binding_expr(&mut self, name: &str, _value: &Expr) -> EvalResult {
        if name.starts_with('$') {
            self.ensure_state_default(name);
        }
        EvalResult {
            node: Node::Binding(Binding::new(name.to_owned())),
            unresolved: false,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_object_expr(&mut self, entries: &[(String, Expr)], ctx: &EvalContext) -> EvalResult {
        let mut converted = Vec::with_capacity(entries.len());
        for (index, (key, value)) in entries.iter().enumerate() {
            let entry_ctx = ctx.with_object_entry(index);
            let result = self.eval_expr(value, &entry_ctx);
            converted.push((key.clone(), result.node));
        }
        let node = if converted
            .iter()
            .all(|(_, value)| value.to_plain_value().is_some())
        {
            let mut object = Object::with_capacity(converted.len());
            for (key, value) in converted {
                object.insert(key, value.to_plain_value().unwrap_or(Value::Null));
            }
            Node::Value(Value::Object(object))
        } else {
            Node::Object(converted)
        };
        EvalResult {
            node,
            unresolved: false,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_unary_expr(&mut self, op: UnaryOp, expr: &Expr, ctx: &EvalContext) -> EvalResult {
        let inner = self.eval_expr(expr, ctx);
        let node = match op {
            UnaryOp::Not => Node::Value(Value::Bool(!ops::is_truthy(&inner.node))),
            UnaryOp::Negate => ops::negate(&inner.node),
        };
        EvalResult {
            node,
            unresolved: inner.unresolved,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_binary_expr(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        ctx: &EvalContext,
    ) -> EvalResult {
        if op == BinaryOp::Or {
            let left_result = self.eval_expr(left, ctx);
            if ops::is_truthy(&left_result.node) {
                return left_result;
            }
            return self.eval_expr(right, ctx);
        }
        if op == BinaryOp::And {
            let left_result = self.eval_expr(left, ctx);
            if !ops::is_truthy(&left_result.node) {
                return left_result;
            }
            return self.eval_expr(right, ctx);
        }
        let left_result = self.eval_expr(left, ctx);
        let right_result = self.eval_expr(right, ctx);
        let loose_equal = if matches!(op, BinaryOp::Equal | BinaryOp::NotEqual) {
            self.loose_equal_expressions(&left_result.node, &right_result.node, left, right)
        } else {
            false
        };
        let node = match op {
            BinaryOp::Or | BinaryOp::And => unreachable!(),
            BinaryOp::Equal => Node::Value(Value::Bool(loose_equal)),
            BinaryOp::NotEqual => Node::Value(Value::Bool(!loose_equal)),
            BinaryOp::Greater => Node::Value(Value::Bool(ops::greater(
                &left_result.node,
                &right_result.node,
            ))),
            BinaryOp::Less => Node::Value(Value::Bool(ops::less(
                &left_result.node,
                &right_result.node,
            ))),
            BinaryOp::GreaterEqual => Node::Value(Value::Bool(ops::greater_equal(
                &left_result.node,
                &right_result.node,
            ))),
            BinaryOp::LessEqual => Node::Value(Value::Bool(ops::less_equal(
                &left_result.node,
                &right_result.node,
            ))),
            BinaryOp::Add => ops::add(&left_result.node, &right_result.node),
            BinaryOp::Subtract => ops::subtract(&left_result.node, &right_result.node),
            BinaryOp::Multiply => ops::multiply(&left_result.node, &right_result.node),
            BinaryOp::Divide => ops::divide(&left_result.node, &right_result.node),
            BinaryOp::Remainder => ops::remainder(&left_result.node, &right_result.node),
        };
        EvalResult {
            node,
            unresolved: left_result.unresolved || right_result.unresolved,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    fn loose_equal_expressions(
        &self,
        left_node: &Node,
        right_node: &Node,
        left_expr: &Expr,
        right_expr: &Expr,
    ) -> bool {
        if ops::is_object_like(left_node) && ops::is_object_like(right_node) {
            let left_identity = self.expression_identity(left_expr);
            left_identity.is_some() && left_identity == self.expression_identity(right_expr)
        } else {
            ops::loose_equal(left_node, right_node)
        }
    }

    /// Resolves the identity source of an expression for object-like equality.
    ///
    /// The pure value model has no public object identity, so same-referent
    /// equality is derived from expression provenance: groups are stripped,
    /// simple statement aliases (including member/index aliases) are followed,
    /// member and index reads append property-key segments to their base
    /// identity, and state references, active `@Each` loop bindings, and
    /// terminal statement names identify distinct referents. Literal scalar
    /// index keys normalize through coercion (so `obj["child"]` matches
    /// `obj.child`), stable index references use their own identity, and
    /// dynamic or unresolved accesses return `None` so distinct occurrences
    /// compare unequal.
    fn expression_identity(&self, expr: &Expr) -> Option<ValueIdentity> {
        let mut visiting: HashSet<String> = HashSet::new();
        self.expression_identity_inner(expr, true, &mut visiting)
    }

    fn expression_identity_inner(
        &self,
        expr: &Expr,
        loop_bindings_visible: bool,
        visiting: &mut HashSet<String>,
    ) -> Option<ValueIdentity> {
        match unwrapped_expr(expr) {
            Expr::Reference { name, .. } => {
                if loop_bindings_visible {
                    if let Some(index) = self
                        .loop_bindings
                        .iter()
                        .rposition(|(binding, _)| binding == name)
                    {
                        return Some(ValueIdentity::LoopBinding(index));
                    }
                }
                if name.starts_with('$') {
                    return Some(ValueIdentity::State(name.clone()));
                }
                let &statement_index = self.last.get(name.as_str())?;
                if !visiting.insert(name.clone()) {
                    return None;
                }
                let body = unwrapped_expr(&self.asts[statement_index].expr);
                let identity = match body {
                    Expr::Reference { .. } | Expr::Member { .. } | Expr::Index { .. } => {
                        self.expression_identity_inner(body, false, visiting)
                    }
                    _ => Some(ValueIdentity::Statement(name.clone())),
                };
                visiting.remove(name);
                identity
            }
            Expr::Member { object, field } => {
                let base =
                    self.expression_identity_inner(object, loop_bindings_visible, visiting)?;
                Some(ValueIdentity::Property {
                    base: Box::new(base),
                    key: PropertyKey::Scalar(field.clone()),
                })
            }
            Expr::Index { object, index } => {
                let base =
                    self.expression_identity_inner(object, loop_bindings_visible, visiting)?;
                let key = self.index_key_identity(index, loop_bindings_visible, visiting)?;
                Some(ValueIdentity::Property {
                    base: Box::new(base),
                    key,
                })
            }
            _ => None,
        }
    }

    fn index_key_identity(
        &self,
        index: &Expr,
        loop_bindings_visible: bool,
        visiting: &mut HashSet<String>,
    ) -> Option<PropertyKey> {
        match unwrapped_expr(index) {
            Expr::Literal(literal) => {
                let node = Node::Value(literal_value(literal));
                Some(PropertyKey::Scalar(ops::to_string_coerced(&node)))
            }
            index => {
                let identity =
                    self.expression_identity_inner(index, loop_bindings_visible, visiting)?;
                Some(PropertyKey::Identity(Box::new(identity)))
            }
        }
    }

    #[inline(never)]
    fn eval_ternary_expr(
        &mut self,
        condition: &Expr,
        then_branch: &Expr,
        else_branch: &Expr,
        ctx: &EvalContext,
    ) -> EvalResult {
        let condition_result = self.eval_expr(condition, ctx);
        let mut result = if ops::is_truthy(&condition_result.node) {
            self.eval_expr(then_branch, ctx)
        } else {
            self.eval_expr(else_branch, ctx)
        };
        result.unresolved |= condition_result.unresolved;
        if condition_result.unresolved {
            result.plan = result.plan.map(|_| ActionPlan::empty());
        }
        result
    }

    #[inline(never)]
    fn eval_member_expr(&mut self, object: &Expr, field: &str, ctx: &EvalContext) -> EvalResult {
        let result = self.eval_expr(object, ctx);
        let node = if is_reserved_query_key(field) {
            Node::Value(Value::Null)
        } else {
            ops::member(&result.node, field)
        };
        EvalResult {
            node,
            unresolved: result.unresolved,
            absent: false,
            unknown_component: result.unknown_component,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_index_expr(&mut self, object: &Expr, index: &Expr, ctx: &EvalContext) -> EvalResult {
        let object_result = self.eval_expr(object, ctx);
        let index_result = self.eval_expr(index, ctx);
        let node = if is_reserved_query_key(&ops::to_string_coerced(&index_result.node)) {
            Node::Value(Value::Null)
        } else {
            ops::index(&object_result.node, &index_result.node)
        };
        EvalResult {
            node,
            unresolved: object_result.unresolved || index_result.unresolved,
            absent: false,
            unknown_component: object_result.unknown_component || index_result.unknown_component,
            plan: None,
        }
    }

    fn eval_array(&mut self, items: &[Expr], ctx: &EvalContext) -> EvalResult {
        let mut nodes = Vec::with_capacity(items.len());
        let mut steps = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let element_ctx = ctx.with_array_element(index);
            let result = self.eval_value_position(item, &element_ctx);
            if result.unresolved || result.absent {
                continue;
            }
            if let Some(plan) = result.plan {
                steps.extend(plan.steps);
            }
            nodes.push(result.node);
        }
        EvalResult {
            node: Node::Array(nodes),
            unresolved: false,
            absent: false,
            unknown_component: false,
            plan: (!steps.is_empty()).then_some(ActionPlan { steps }),
        }
    }

    #[inline(never)]
    fn eval_value_position(&mut self, expr: &Expr, ctx: &EvalContext) -> EvalResult {
        let mut inner = expr;
        while let Expr::Group(grouped) = inner {
            inner = grouped;
        }
        if let Expr::Call {
            target: CallTarget::Component(name),
            ..
        } = inner
        {
            if name == "Query" || name == "Mutation" {
                return self.reject_inline_reserved(name, ctx);
            }
        }
        self.eval_expr_positioned(expr, ctx, true)
    }

    #[inline(never)]
    fn reject_inline_reserved(&mut self, name: &str, ctx: &EvalContext) -> EvalResult {
        self.push_diagnostic(
            ctx,
            Diagnostic::new(
                DiagnosticSource::Parser,
                codes::INLINE_RESERVED,
                format!("{name} is only valid as the whole right side of a statement"),
            ),
        );
        EvalResult {
            node: Node::Value(Value::Null),
            unresolved: false,
            absent: true,
            unknown_component: false,
            plan: None,
        }
    }

    fn eval_call(
        &mut self,
        target: &CallTarget,
        args: &[Expr],
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        match target {
            CallTarget::Function(name) => self.eval_function(name, args, ctx),
            CallTarget::Component(name) => {
                self.eval_component_call(name, args, ctx, value_position)
            }
        }
    }

    fn eval_function(&mut self, name: &str, args: &[Expr], ctx: &EvalContext) -> EvalResult {
        if name == "Each" {
            return self.eval_each(args, ctx);
        }
        if !builtins::is_builtin(name) {
            if name == "Action" {
                return self.eval_action_wrapper(args, ctx);
            }
            if is_action_name(name) {
                return self.eval_builtin_action(name, args, ctx);
            }
            if let Some(action) = self.library.action(name).cloned() {
                return self.eval_custom_action(&action, args, ctx);
            }
            if let Some(function) = self.library.function(name).cloned() {
                return self.eval_custom_function(&function, args, ctx);
            }
            self.push_diagnostic(
                ctx,
                Diagnostic::new(
                    DiagnosticSource::Parser,
                    codes::UNKNOWN_FUNCTION,
                    format!("Unknown function @{name}"),
                )
                .with_hint(self.available_function_names_hint()),
            );
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: false,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        let mut evaluated = Vec::with_capacity(args.len());
        let mut unresolved = false;
        for (index, argument) in args.iter().enumerate() {
            let argument_ctx = ctx.with_argument(index);
            let result = self.eval_expr(argument, &argument_ctx);
            unresolved |= result.unresolved;
            evaluated.push(result.node);
        }
        let node = {
            let mut charge = || self.charge_step();
            builtins::call(name, &evaluated, &mut charge)
        };
        if self.step_exceeded {
            return EvalResult {
                node: ops::null_value(),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        EvalResult {
            node,
            unresolved,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    fn eval_action_wrapper(&mut self, args: &[Expr], ctx: &EvalContext) -> EvalResult {
        let mut unresolved = false;
        let mut calls = Vec::new();
        let mut steps = Vec::new();
        for (index, argument) in args.iter().enumerate() {
            let argument_ctx = ctx.with_argument(index);
            let result = self.eval_value_position(argument, &argument_ctx);
            if self.step_exceeded {
                return EvalResult {
                    node: ops::null_value(),
                    unresolved: true,
                    absent: false,
                    unknown_component: false,
                    plan: None,
                };
            }
            unresolved |= result.unresolved;
            if result.absent {
                continue;
            }
            if let Some(plan) = result.plan {
                steps.extend(plan.steps);
            }
            collect_action_calls(&result.node, &mut calls);
        }
        EvalResult {
            node: Node::Action(EvaluatedAction::new(calls)),
            unresolved,
            absent: false,
            unknown_component: false,
            plan: Some(ActionPlan { steps }),
        }
    }

    /// Computes a side-effect-free action-call summary for a deferred `@Set`
    /// value without evaluating it through the revision budget or invoking
    /// functions. Expressions containing any call or referencing a derived
    /// statement are summarized with a deterministic `null` placeholder; the
    /// retained [`SetStep`] still evaluates the full expression when the step
    /// runs.
    fn preview_set_value(&self, expr: &Expr) -> Option<Node> {
        self.preview_set_value_at(expr, 0)
    }

    fn preview_set_value_at(&self, expr: &Expr, depth: usize) -> Option<Node> {
        if depth >= HARD_EVAL_DEPTH_CEILING {
            return None;
        }
        let next_depth = depth + 1;
        match expr {
            Expr::Literal(literal) => Some(Node::Value(literal_value(literal))),
            Expr::Reference { name, .. } => {
                if let Some(node) = self.lookup_loop_binding(name) {
                    return Some(node.clone());
                }
                if name.starts_with('$') {
                    return Some(Node::Value(
                        self.state.get(name).cloned().unwrap_or(Value::Null),
                    ));
                }
                None
            }
            Expr::Binding { name, .. } => Some(Node::Binding(Binding::new(name.clone()))),
            Expr::Array(items) => {
                let mut nodes = Vec::with_capacity(items.len());
                for item in items {
                    nodes.push(self.preview_set_value_at(item, next_depth)?);
                }
                Some(Node::Array(nodes))
            }
            Expr::Object(entries) => {
                let mut converted = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    converted.push((key.clone(), self.preview_set_value_at(value, next_depth)?));
                }
                if converted
                    .iter()
                    .all(|(_, value)| value.to_plain_value().is_some())
                {
                    let mut object = Object::with_capacity(converted.len());
                    for (key, value) in converted {
                        object.insert(key, value.to_plain_value().unwrap_or(Value::Null));
                    }
                    Some(Node::Value(Value::Object(object)))
                } else {
                    Some(Node::Object(converted))
                }
            }
            Expr::Call { .. } => None,
            Expr::Group(inner) => self.preview_set_value_at(inner, next_depth),
            Expr::Unary { op, expr } => {
                let inner = self.preview_set_value_at(expr, next_depth)?;
                let node = match op {
                    UnaryOp::Not => Node::Value(Value::Bool(!ops::is_truthy(&inner))),
                    UnaryOp::Negate => ops::negate(&inner),
                };
                Some(node)
            }
            Expr::Binary {
                op, left, right, ..
            } => match *op {
                BinaryOp::Or => {
                    let left = self.preview_set_value_at(left, next_depth)?;
                    if ops::is_truthy(&left) {
                        Some(left)
                    } else {
                        self.preview_set_value_at(right, next_depth)
                    }
                }
                BinaryOp::And => {
                    let left = self.preview_set_value_at(left, next_depth)?;
                    if !ops::is_truthy(&left) {
                        Some(left)
                    } else {
                        self.preview_set_value_at(right, next_depth)
                    }
                }
                operation => {
                    let left_node = self.preview_set_value_at(left, next_depth)?;
                    let right_node = self.preview_set_value_at(right, next_depth)?;
                    let loose_equal = if matches!(operation, BinaryOp::Equal | BinaryOp::NotEqual) {
                        self.loose_equal_expressions(&left_node, &right_node, left, right)
                    } else {
                        false
                    };
                    let node = match operation {
                        BinaryOp::Equal => Node::Value(Value::Bool(loose_equal)),
                        BinaryOp::NotEqual => Node::Value(Value::Bool(!loose_equal)),
                        BinaryOp::Greater => {
                            Node::Value(Value::Bool(ops::greater(&left_node, &right_node)))
                        }
                        BinaryOp::Less => {
                            Node::Value(Value::Bool(ops::less(&left_node, &right_node)))
                        }
                        BinaryOp::GreaterEqual => {
                            Node::Value(Value::Bool(ops::greater_equal(&left_node, &right_node)))
                        }
                        BinaryOp::LessEqual => {
                            Node::Value(Value::Bool(ops::less_equal(&left_node, &right_node)))
                        }
                        BinaryOp::Add => ops::add(&left_node, &right_node),
                        BinaryOp::Subtract => ops::subtract(&left_node, &right_node),
                        BinaryOp::Multiply => ops::multiply(&left_node, &right_node),
                        BinaryOp::Divide => ops::divide(&left_node, &right_node),
                        BinaryOp::Remainder => ops::remainder(&left_node, &right_node),
                        BinaryOp::Or | BinaryOp::And => unreachable!(),
                    };
                    Some(node)
                }
            },
            Expr::Ternary {
                condition,
                then_branch,
                else_branch,
            } => {
                let condition = self.preview_set_value_at(condition, next_depth)?;
                if ops::is_truthy(&condition) {
                    self.preview_set_value_at(then_branch, next_depth)
                } else {
                    self.preview_set_value_at(else_branch, next_depth)
                }
            }
            Expr::Member { object, field } => {
                let object = self.preview_set_value_at(object, next_depth)?;
                if is_reserved_query_key(field) {
                    Some(Node::Value(Value::Null))
                } else {
                    Some(ops::member(&object, field))
                }
            }
            Expr::Index { object, index } => {
                let object = self.preview_set_value_at(object, next_depth)?;
                let index = self.preview_set_value_at(index, next_depth)?;
                if is_reserved_query_key(&ops::to_string_coerced(&index)) {
                    Some(Node::Value(Value::Null))
                } else {
                    Some(ops::index(&object, &index))
                }
            }
        }
    }

    fn eval_builtin_action(&mut self, name: &str, args: &[Expr], ctx: &EvalContext) -> EvalResult {
        let mut unresolved = false;
        let mut step = None;
        let call = match name {
            "Set" => {
                let Some(target) = args.first().and_then(state_target_name) else {
                    return no_action(false);
                };
                let Some(value_expr) = args.get(1) else {
                    return no_action(false);
                };
                let value_ctx = ctx.with_argument(1);
                let mut inner = value_expr;
                while let Expr::Group(grouped) = inner {
                    inner = grouped;
                }
                if let Expr::Call {
                    target: CallTarget::Component(reserved),
                    ..
                } = inner
                {
                    if reserved == "Query" || reserved == "Mutation" {
                        let _ = self.reject_inline_reserved(reserved, &value_ctx);
                        return no_action(false);
                    }
                }
                let value_node = self
                    .preview_set_value(value_expr)
                    .unwrap_or_else(ops::null_value);
                step = Some(ActionStep::Set(SetStep {
                    target: target.clone(),
                    value: Box::new(value_expr.clone()),
                    loop_bindings: self.loop_bindings.clone(),
                    statement_id: ctx.statement_id.clone(),
                    error_path: value_ctx.error_path.clone(),
                }));
                ActionCall::new("Set", vec![Node::Value(Value::String(target)), value_node])
            }
            "Reset" => {
                if args.is_empty() {
                    return no_action(false);
                }
                let mut call_args = Vec::with_capacity(args.len());
                let mut targets = Vec::with_capacity(args.len());
                for argument in args {
                    let Some(target) = state_target_name(argument) else {
                        return no_action(false);
                    };
                    call_args.push(Node::Value(Value::String(target.clone())));
                    let default = self.state_default_expr(&target).map(Box::new);
                    targets.push(ResetTarget {
                        statement_id: target.clone(),
                        name: target,
                        default,
                        error_path: String::new(),
                    });
                }
                step = Some(ActionStep::Reset(ResetStep {
                    targets,
                    loop_bindings: self.loop_bindings.clone(),
                }));
                ActionCall::new("Reset", call_args)
            }
            "Run" => {
                let Some(target) = args.first().and_then(statement_target_name) else {
                    return no_action(false);
                };
                step = Some(ActionStep::Run {
                    target: target.clone(),
                });
                ActionCall::new("Run", vec![Node::Value(Value::String(target))])
            }
            "ToAssistant" => {
                let Some(message_expr) = args.first() else {
                    return no_action(false);
                };
                let message = self.eval_value_position(message_expr, &ctx.with_argument(0));
                unresolved |= message.unresolved;
                if self.step_exceeded {
                    return step_exceeded_action();
                }
                if message.absent {
                    return no_action(unresolved);
                }
                let message_text = ops::to_string_coerced(&message.node);
                let mut call_args = vec![message.node];
                let mut context_value = None;
                if let Some(context_expr) = args.get(1) {
                    let context = self.eval_value_position(context_expr, &ctx.with_argument(1));
                    unresolved |= context.unresolved;
                    if self.step_exceeded {
                        return step_exceeded_action();
                    }
                    if !context.absent && !matches!(context.node, Node::Value(Value::Null)) {
                        context_value = context.node.to_plain_value();
                        call_args.push(context.node);
                    }
                }
                if !unresolved {
                    step = Some(ActionStep::ContinueConversation {
                        message: message_text,
                        context: context_value,
                    });
                }
                ActionCall::new("ToAssistant", call_args)
            }
            "OpenUrl" => {
                let Some(url_expr) = args.first() else {
                    return no_action(false);
                };
                let url = self.eval_value_position(url_expr, &ctx.with_argument(0));
                unresolved |= url.unresolved;
                if self.step_exceeded {
                    return step_exceeded_action();
                }
                if url.absent {
                    return no_action(unresolved);
                }
                let url_text = ops::to_string_coerced(&url.node);
                if !unresolved {
                    step = Some(ActionStep::OpenUrl { url: url_text });
                }
                ActionCall::new("OpenUrl", vec![url.node])
            }
            _ => return no_action(false),
        };
        let plan = if unresolved {
            ActionPlan::empty()
        } else if let Some(step) = step {
            ActionPlan::single(step)
        } else {
            ActionPlan::empty()
        };
        EvalResult {
            node: Node::Action(EvaluatedAction::single(call)),
            unresolved,
            absent: false,
            unknown_component: false,
            plan: Some(plan),
        }
    }

    fn eval_custom_action(
        &mut self,
        action: &ValidatedAction,
        args: &[Expr],
        ctx: &EvalContext,
    ) -> EvalResult {
        let hint = signature_hint(&action.name, &action.params);
        let mut resolved: Vec<Option<Value>> = Vec::with_capacity(action.params.len());
        let mut unresolved = false;
        let mut call_valid = true;

        for (index, param) in action.params.iter().enumerate() {
            let param_ctx = ctx.with_parameter(index, &param.name);
            let default = function_param_default(param);
            let slot = match args.get(index) {
                None => {
                    if param.declared_required {
                        let path = param_ctx.error_path.clone();
                        self.report_function_arg(
                            &param_ctx,
                            DiagnosticSource::Parser,
                            codes::MISSING_REQUIRED,
                            format!("missing required argument \"{path}\" for @{}", action.name),
                            &hint,
                        );
                        call_valid = false;
                    }
                    default
                }
                Some(argument) => {
                    let literal = is_literal_argument(argument);
                    let result = self.eval_value_position(argument, &param_ctx);
                    unresolved |= result.unresolved;
                    if self.step_exceeded {
                        return step_exceeded_action();
                    }
                    if result.absent {
                        if param.declared_required {
                            let path = param_ctx.error_path.clone();
                            self.report_function_arg(
                                &param_ctx,
                                DiagnosticSource::Parser,
                                codes::MISSING_REQUIRED,
                                format!(
                                    "missing required argument \"{path}\" for @{}",
                                    action.name
                                ),
                                &hint,
                            );
                            call_valid = false;
                        }
                        default
                    } else if is_null_node(&result.node) {
                        if param.declared_required {
                            let path = param_ctx.error_path.clone();
                            if literal {
                                self.report_function_arg(
                                    &param_ctx,
                                    DiagnosticSource::Parser,
                                    codes::NULL_REQUIRED,
                                    format!("required argument \"{path}\" is null"),
                                    &hint,
                                );
                            } else if default.is_some() {
                                self.report_function_arg(
                                    &param_ctx,
                                    DiagnosticSource::Runtime,
                                    codes::RUNTIME_ERROR,
                                    format!("required argument \"{path}\" is null"),
                                    &hint,
                                );
                            }
                            call_valid = false;
                            None
                        } else {
                            default
                        }
                    } else if schema_matches(self.library, &param.schema, &result.node) {
                        match self.validate_action_array_items(
                            param,
                            &hint,
                            result.node,
                            literal,
                            &param_ctx,
                        ) {
                            Some(node) => match node.to_plain_value() {
                                Some(value) => Some(value),
                                None => {
                                    let path = param_ctx.error_path.clone();
                                    let (source, code) = if literal {
                                        (DiagnosticSource::Parser, codes::TYPE_MISMATCH)
                                    } else {
                                        (DiagnosticSource::Runtime, codes::RUNTIME_ERROR)
                                    };
                                    self.report_function_arg(
                                        &param_ctx,
                                        source,
                                        code,
                                        format!("argument \"{path}\" does not match schema"),
                                        &hint,
                                    );
                                    call_valid = false;
                                    None
                                }
                            },
                            None => {
                                call_valid = false;
                                None
                            }
                        }
                    } else {
                        let path = param_ctx.error_path.clone();
                        let (source, code) = if literal {
                            (DiagnosticSource::Parser, codes::TYPE_MISMATCH)
                        } else {
                            (DiagnosticSource::Runtime, codes::RUNTIME_ERROR)
                        };
                        self.report_function_arg(
                            &param_ctx,
                            source,
                            code,
                            format!("argument \"{path}\" does not match schema"),
                            &hint,
                        );
                        call_valid = false;
                        None
                    }
                }
            };
            resolved.push(slot);
        }
        if self.step_exceeded {
            return step_exceeded_action();
        }
        if !call_valid {
            return no_action(unresolved);
        }

        while matches!(resolved.last(), Some(None)) {
            resolved.pop();
        }
        let mut params = Object::new();
        for (param, slot) in action.params.iter().zip(resolved.iter()) {
            params.insert(param.name.clone(), slot.clone().unwrap_or(Value::Null));
        }
        let call_args = resolved
            .iter()
            .map(|slot| Node::Value(slot.clone().unwrap_or(Value::Null)))
            .collect();
        let plan = if unresolved {
            ActionPlan::empty()
        } else {
            ActionPlan::single(ActionStep::CustomAction {
                name: action.name.clone(),
                params,
            })
        };
        EvalResult {
            node: Node::Action(EvaluatedAction::single(ActionCall::new(
                action.name.clone(),
                call_args,
            ))),
            unresolved,
            absent: false,
            unknown_component: false,
            plan: Some(plan),
        }
    }

    fn validate_action_array_items(
        &mut self,
        param: &ValidatedProp,
        hint: &str,
        node: Node,
        literal: bool,
        ctx: &EvalContext,
    ) -> Option<Node> {
        let Some(items_schema) = param
            .schema
            .as_object()
            .and_then(|object| object.get("items"))
            .cloned()
        else {
            return Some(node);
        };
        let elements = match node {
            Node::Array(items) => items,
            Node::Value(Value::Array(items)) => items.into_iter().map(Node::Value).collect(),
            other => return Some(other),
        };
        let mut kept = Vec::with_capacity(elements.len());
        let mut valid = true;
        for (index, element) in elements.into_iter().enumerate() {
            if matches!(&element, Node::Value(Value::Null)) {
                kept.push(element);
                continue;
            }
            if schema_matches(self.library, &items_schema, &element)
                && element.to_plain_value().is_some()
            {
                kept.push(element);
            } else {
                valid = false;
                let item_ctx = ctx.with_error_array_element(index);
                let path = item_ctx.error_path.clone();
                let (source, code) = if literal {
                    (DiagnosticSource::Parser, codes::TYPE_MISMATCH)
                } else {
                    (DiagnosticSource::Runtime, codes::RUNTIME_ERROR)
                };
                self.report_function_arg(
                    &item_ctx,
                    source,
                    code,
                    format!("array item \"{path}\" does not match schema"),
                    hint,
                );
            }
        }
        if valid { Some(Node::Array(kept)) } else { None }
    }

    fn eval_custom_function(
        &mut self,
        function: &ValidatedFunction,
        args: &[Expr],
        ctx: &EvalContext,
    ) -> EvalResult {
        let hint = signature_hint(&function.name, &function.params);
        let mut resolved: Vec<Option<Value>> = Vec::with_capacity(function.params.len());
        let mut unresolved = false;
        let mut call_valid = true;

        for (index, param) in function.params.iter().enumerate() {
            let param_ctx = ctx.with_parameter(index, &param.name);
            let resolution = match args.get(index) {
                None => self.resolve_missing_function_arg(function, param, &hint, &param_ctx),
                Some(argument) => {
                    let literal = is_literal_argument(argument);
                    let result = self.eval_value_position(argument, &param_ctx);
                    unresolved |= result.unresolved;
                    if self.step_exceeded {
                        return EvalResult {
                            node: ops::null_value(),
                            unresolved: true,
                            absent: false,
                            unknown_component: false,
                            plan: None,
                        };
                    }
                    if result.absent {
                        self.resolve_missing_function_arg(function, param, &hint, &param_ctx)
                    } else {
                        self.resolve_function_arg(param, &hint, result, literal, &param_ctx)
                    }
                }
            };
            match resolution {
                FunctionArgResolution::Keep(value) => resolved.push(Some(value)),
                FunctionArgResolution::Omit => resolved.push(None),
                FunctionArgResolution::Fail => {
                    call_valid = false;
                    resolved.push(None);
                }
            }
        }

        if args.len() > function.params.len() {
            self.push_deferred_diagnostic(
                ctx,
                Diagnostic::new(
                    DiagnosticSource::Parser,
                    codes::EXCESS_ARGS,
                    format!("too many arguments for {}", function.name),
                )
                .with_hint(hint),
            );
        }
        if self.step_exceeded {
            return EvalResult {
                node: ops::null_value(),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        if !call_valid {
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }

        while matches!(resolved.last(), Some(None)) {
            resolved.pop();
        }
        let evaluated: Vec<Value> = resolved
            .into_iter()
            .map(|slot| slot.unwrap_or(Value::Null))
            .collect();

        let Some(implementation) = self.functions.get(&function.name).cloned() else {
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        };
        if !self.charge_step() {
            return EvalResult {
                node: ops::null_value(),
                unresolved: true,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| implementation.call(&evaluated)));
        let node = match outcome {
            Ok(Ok(value)) => {
                if !value_within_nesting_depth(&value) {
                    drop_value_iteratively(value);
                    self.push_deferred_diagnostic(
                        ctx,
                        Diagnostic::new(
                            DiagnosticSource::Runtime,
                            codes::RUNTIME_ERROR,
                            format!(
                                "custom function @{} returned a value nested deeper than the supported limit",
                                function.name
                            ),
                        ),
                    );
                    ops::null_value()
                } else if value_matches_schema(self.library, &function.returns_schema, &value) {
                    Node::Value(value)
                } else {
                    self.push_deferred_diagnostic(
                        ctx,
                        Diagnostic::new(
                            DiagnosticSource::Runtime,
                            codes::RUNTIME_ERROR,
                            format!(
                                "custom function @{} returned a value that does not match its declared returns schema",
                                function.name
                            ),
                        ),
                    );
                    ops::null_value()
                }
            }
            Ok(Err(error)) => {
                self.push_deferred_diagnostic(
                    ctx,
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!(
                            "custom function @{} failed: {}",
                            function.name,
                            error.message()
                        ),
                    ),
                );
                ops::null_value()
            }
            Err(_) => {
                self.push_deferred_diagnostic(
                    ctx,
                    Diagnostic::new(
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("custom function @{} panicked", function.name),
                    ),
                );
                ops::null_value()
            }
        };
        EvalResult {
            node,
            unresolved,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    fn resolve_missing_function_arg(
        &mut self,
        function: &ValidatedFunction,
        param: &ValidatedProp,
        hint: &str,
        ctx: &EvalContext,
    ) -> FunctionArgResolution {
        let default = function_param_default(param);
        if param.declared_required {
            let path = ctx.error_path.clone();
            self.report_function_arg(
                ctx,
                DiagnosticSource::Parser,
                codes::MISSING_REQUIRED,
                format!(
                    "missing required argument \"{path}\" for @{}",
                    function.name
                ),
                hint,
            );
            if let Some(value) = default {
                FunctionArgResolution::Keep(value)
            } else {
                FunctionArgResolution::Fail
            }
        } else if let Some(value) = default {
            FunctionArgResolution::Keep(value)
        } else {
            FunctionArgResolution::Omit
        }
    }

    fn resolve_function_arg(
        &mut self,
        param: &ValidatedProp,
        hint: &str,
        result: EvalResult,
        literal: bool,
        ctx: &EvalContext,
    ) -> FunctionArgResolution {
        let default = function_param_default(param);
        if is_null_node(&result.node) {
            if param.declared_required {
                if literal {
                    let path = ctx.error_path.clone();
                    self.report_function_arg(
                        ctx,
                        DiagnosticSource::Parser,
                        codes::NULL_REQUIRED,
                        format!("required argument \"{path}\" is null"),
                        hint,
                    );
                } else if default.is_some() {
                    let path = ctx.error_path.clone();
                    self.report_function_arg(
                        ctx,
                        DiagnosticSource::Runtime,
                        codes::RUNTIME_ERROR,
                        format!("required argument \"{path}\" is null"),
                        hint,
                    );
                }
                return if let Some(value) = default {
                    FunctionArgResolution::Keep(value)
                } else {
                    FunctionArgResolution::Fail
                };
            }
            return if let Some(value) = default {
                FunctionArgResolution::Keep(value)
            } else {
                FunctionArgResolution::Omit
            };
        }

        if schema_matches(self.library, &param.schema, &result.node) {
            let node = self.validate_function_array_items(param, hint, result.node, literal, ctx);
            if let Some(value) = node.to_plain_value() {
                return FunctionArgResolution::Keep(value);
            }
        }

        let (source, code) = if literal {
            (DiagnosticSource::Parser, codes::TYPE_MISMATCH)
        } else {
            (DiagnosticSource::Runtime, codes::RUNTIME_ERROR)
        };
        let path = ctx.error_path.clone();
        self.report_function_arg(
            ctx,
            source,
            code,
            format!("argument \"{path}\" does not match schema"),
            hint,
        );
        if let Some(value) = default {
            FunctionArgResolution::Keep(value)
        } else if param.declared_required {
            FunctionArgResolution::Fail
        } else {
            FunctionArgResolution::Omit
        }
    }

    fn validate_function_array_items(
        &mut self,
        param: &ValidatedProp,
        hint: &str,
        node: Node,
        literal: bool,
        ctx: &EvalContext,
    ) -> Node {
        let Some(items_schema) = param
            .schema
            .as_object()
            .and_then(|object| object.get("items"))
            .cloned()
        else {
            return node;
        };
        let elements = match node {
            Node::Array(items) => items,
            Node::Value(Value::Array(items)) => items.into_iter().map(Node::Value).collect(),
            other => return other,
        };
        let mut kept = Vec::with_capacity(elements.len());
        for (index, element) in elements.into_iter().enumerate() {
            if matches!(&element, Node::Value(Value::Null)) {
                kept.push(element);
                continue;
            }
            if schema_matches(self.library, &items_schema, &element)
                && element.to_plain_value().is_some()
            {
                kept.push(element);
            } else {
                let item_ctx = ctx.with_error_array_element(index);
                let path = item_ctx.error_path.clone();
                let (source, code) = if literal {
                    (DiagnosticSource::Parser, codes::TYPE_MISMATCH)
                } else {
                    (DiagnosticSource::Runtime, codes::RUNTIME_ERROR)
                };
                self.report_function_arg(
                    &item_ctx,
                    source,
                    code,
                    format!("array item \"{path}\" does not match schema"),
                    hint,
                );
            }
        }
        Node::Array(kept)
    }

    fn report_function_arg(
        &mut self,
        ctx: &EvalContext,
        source: DiagnosticSource,
        code: &str,
        message: String,
        hint: &str,
    ) {
        let path = ctx.error_path.clone();
        self.push_deferred_diagnostic(
            ctx,
            Diagnostic::new(source, code, message)
                .with_path(path)
                .with_hint(hint.to_owned()),
        );
    }

    fn eval_each(&mut self, args: &[Expr], ctx: &EvalContext) -> EvalResult {
        if args.len() < 3 {
            return EvalResult {
                node: Node::Array(Vec::new()),
                unresolved: false,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        let arg_ctx = ctx.with_argument(0);
        let array_result = self.eval_expr(&args[0], &arg_ctx);
        let unresolved = array_result.unresolved;
        let Some(items) = ops::array_items(&array_result.node) else {
            return EvalResult {
                node: Node::Array(Vec::new()),
                unresolved,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        };
        let Some(var_name) = each_var_name(&args[1]) else {
            return EvalResult {
                node: Node::Array(Vec::new()),
                unresolved,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        };
        let template = &args[2];
        let mut output = Vec::with_capacity(items.len());
        let mut steps = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            if !self.charge_step() {
                break;
            }
            let element_ctx = ctx.with_array_element(index);
            self.loop_bindings.push((var_name.clone(), item));
            let result = self.eval_expr(template, &element_ctx);
            self.loop_bindings.pop();
            if self.step_exceeded {
                break;
            }
            if result.unresolved || result.absent {
                continue;
            }
            if let Some(plan) = result.plan {
                steps.extend(plan.steps);
            }
            output.push(result.node);
        }
        EvalResult {
            node: Node::Array(output),
            unresolved,
            absent: false,
            unknown_component: false,
            plan: if unresolved {
                None
            } else {
                (!steps.is_empty()).then_some(ActionPlan { steps })
            },
        }
    }

    fn lookup_loop_binding(&self, name: &str) -> Option<&Node> {
        self.loop_bindings
            .iter()
            .rev()
            .find(|(binding, _)| binding == name)
            .map(|(_, node)| node)
    }

    fn available_function_names_hint(&self) -> String {
        let mut names: Vec<String> = builtins::BUILTIN_NAMES
            .iter()
            .map(|name| format!("@{name}"))
            .collect();
        for function in self.library.functions() {
            names.push(format!("@{}", function.name));
        }
        for action in self.library.actions() {
            names.push(format!("@{}", action.name));
        }
        for name in self.functions.names() {
            let rendered = format!("@{name}");
            if !names.contains(&rendered) {
                names.push(rendered);
            }
        }
        for action in ["Set", "Reset", "Run", "ToAssistant", "OpenUrl"] {
            names.push(format!("@{action}"));
        }
        format!("Available functions: {}", names.join(", "))
    }

    #[inline(never)]
    fn eval_component_call(
        &mut self,
        name: &str,
        args: &[Expr],
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        if name == "Query" || name == "Mutation" {
            return EvalResult {
                node: Node::Value(Value::Null),
                unresolved: false,
                absent: false,
                unknown_component: false,
                plan: None,
            };
        }
        if name == "Action" {
            return self.eval_action_wrapper(args, ctx);
        }
        let Some(component) = self.library.component(name).cloned() else {
            return self.eval_unknown_component(name, ctx, value_position);
        };
        self.eval_known_component(&component, args, ctx)
    }

    #[inline(never)]
    fn eval_unknown_component(
        &mut self,
        name: &str,
        ctx: &EvalContext,
        value_position: bool,
    ) -> EvalResult {
        self.push_diagnostic(
            ctx,
            Diagnostic::new(
                DiagnosticSource::Parser,
                codes::UNKNOWN_COMPONENT,
                format!("Unknown component {name}"),
            )
            .with_component(name)
            .with_hint(available_components_hint(self.library)),
        );
        let computed = !value_position;
        EvalResult {
            node: Node::Value(Value::Null),
            unresolved: false,
            absent: !computed,
            unknown_component: computed,
            plan: None,
        }
    }

    #[inline(never)]
    fn eval_known_component(
        &mut self,
        component: &ValidatedComponent,
        args: &[Expr],
        ctx: &EvalContext,
    ) -> EvalResult {
        let outcome = self.eval_component_props(component, args, ctx);
        let (props, drop_component) = match outcome {
            ComponentPropsOutcome::StepExceeded => return step_exceeded_action(),
            ComponentPropsOutcome::Drop => (Vec::new(), true),
            ComponentPropsOutcome::Keep(props) => (props, false),
        };
        if args.len() > component.props.len() {
            self.report_component_excess_args(ctx, component);
        }
        if drop_component {
            return absent_result();
        }
        self.assemble_component_result(component, props, ctx)
    }

    #[inline(never)]
    fn assemble_component_result(
        &mut self,
        component: &ValidatedComponent,
        props: Vec<EvaluatedProp>,
        ctx: &EvalContext,
    ) -> EvalResult {
        let instance_path_text = ctx
            .instance_path
            .clone()
            .unwrap_or_else(|| component.name.clone());
        let instance_path = InstancePath::from_string(instance_path_text);
        if ctx.at_statement_root {
            self.origins
                .insert(instance_path.as_str().to_owned(), ctx.statement_id.clone());
        }
        let instance = ComponentInstance::new(instance_path, component.name.clone(), props);
        EvalResult {
            node: Node::Component(instance),
            unresolved: false,
            absent: false,
            unknown_component: false,
            plan: None,
        }
    }

    #[inline(never)]
    fn report_component_excess_args(&mut self, ctx: &EvalContext, component: &ValidatedComponent) {
        let hint = signature_hint(&component.name, &component.props);
        self.push_diagnostic(
            ctx,
            Diagnostic::new(
                DiagnosticSource::Parser,
                codes::EXCESS_ARGS,
                format!("too many arguments for {}", component.name),
            )
            .with_component(component.name.clone())
            .with_hint(hint),
        );
    }

    #[inline(never)]
    fn eval_component_props(
        &mut self,
        component: &ValidatedComponent,
        args: &[Expr],
        ctx: &EvalContext,
    ) -> ComponentPropsOutcome {
        let hint = signature_hint(&component.name, &component.props);
        let component_path = ctx
            .instance_path
            .clone()
            .unwrap_or_else(|| component.name.clone());
        let mut props = Vec::new();
        let mut drop_component = false;
        for (index, prop_schema) in component.props.iter().enumerate() {
            let prop_ctx = ctx.with_prop(&prop_schema.name);
            let evaluated = self.eval_component_arg(prop_schema, args.get(index), &prop_ctx);
            if self.step_exceeded {
                return ComponentPropsOutcome::StepExceeded;
            }
            let action_plan = evaluated.as_ref().and_then(|result| result.plan.clone());
            match self.resolve_prop(component, prop_schema, &hint, evaluated, &prop_ctx) {
                PropResolution::Keep(node) => {
                    if matches!(node, Node::Action(_)) {
                        if let Some(plan) = action_plan {
                            self.action_plans
                                .insert((component_path.clone(), prop_schema.name.clone()), plan);
                        }
                    }
                    props.push(EvaluatedProp::new(prop_schema.name.clone(), node));
                }
                PropResolution::Omit => {}
                PropResolution::DropComponent => drop_component = true,
            }
        }
        if drop_component {
            ComponentPropsOutcome::Drop
        } else {
            ComponentPropsOutcome::Keep(props)
        }
    }

    #[inline(never)]
    fn eval_component_arg(
        &mut self,
        prop_schema: &ValidatedProp,
        argument: Option<&Expr>,
        ctx: &EvalContext,
    ) -> Option<EvalResult> {
        let argument = argument?;
        if prop_schema.binding {
            if let Some(binding) = binding_target(argument).map(ToOwned::to_owned) {
                self.ensure_state_default(&binding);
                return Some(EvalResult {
                    node: Node::Binding(Binding::new(binding)),
                    unresolved: false,
                    absent: false,
                    unknown_component: false,
                    plan: None,
                });
            }
        }
        Some(self.eval_value_position(argument, ctx))
    }

    fn resolve_prop(
        &mut self,
        component: &ValidatedComponent,
        prop: &ValidatedProp,
        hint: &str,
        evaluated: Option<EvalResult>,
        ctx: &EvalContext,
    ) -> PropResolution {
        let present = match evaluated {
            Some(result) if result.absent => None,
            other => other,
        };
        match present {
            None => {
                let default = prop_default(prop);
                if prop.declared_required {
                    let path = ctx.error_path.clone();
                    self.push_diagnostic(
                        ctx,
                        Diagnostic::new(
                            DiagnosticSource::Parser,
                            codes::MISSING_REQUIRED,
                            format!("missing required field \"{path}\""),
                        )
                        .with_component(component.name.clone())
                        .with_path(path)
                        .with_hint(hint),
                    );
                    if let Some(default) = default {
                        return PropResolution::Keep(default);
                    }
                    return PropResolution::DropComponent;
                }
                if let Some(default) = default {
                    return PropResolution::Keep(default);
                }
                PropResolution::Omit
            }
            Some(result) if result.unknown_component => PropResolution::Keep(result.node),
            Some(result) if is_null_node(&result.node) => {
                let default = prop_default(prop);
                if prop.declared_required {
                    let path = ctx.error_path.clone();
                    if !(self.streaming && result.unresolved) {
                        self.push_diagnostic(
                            ctx,
                            Diagnostic::new(
                                DiagnosticSource::Parser,
                                codes::NULL_REQUIRED,
                                format!("required field \"{path}\" is null"),
                            )
                            .with_component(component.name.clone())
                            .with_path(path)
                            .with_hint(hint),
                        );
                    }
                    if let Some(default) = default {
                        return PropResolution::Keep(default);
                    }
                    return PropResolution::DropComponent;
                }
                if let Some(default) = default {
                    return PropResolution::Keep(default);
                }
                PropResolution::Omit
            }
            Some(result) => {
                let matched = (prop.binding && matches!(&result.node, Node::Binding(_)))
                    || schema_matches(self.library, &prop.schema, &result.node);
                if matched {
                    let node = self.validate_array_items(component, prop, hint, result.node, ctx);
                    PropResolution::Keep(node)
                } else {
                    let path = ctx.error_path.clone();
                    let stage = if schema_is_enum_restricted(&prop.schema) {
                        DiagnosticStage::Deferred
                    } else {
                        DiagnosticStage::Immediate
                    };
                    self.push_diagnostic_staged(
                        ctx,
                        Diagnostic::new(
                            DiagnosticSource::Parser,
                            codes::TYPE_MISMATCH,
                            format!("field \"{path}\" does not match schema"),
                        )
                        .with_component(component.name.clone())
                        .with_path(path)
                        .with_hint(hint),
                        stage,
                    );
                    if let Some(default) = prop_default(prop) {
                        PropResolution::Keep(default)
                    } else if prop.declared_required {
                        PropResolution::DropComponent
                    } else {
                        PropResolution::Omit
                    }
                }
            }
        }
    }

    fn validate_array_items(
        &mut self,
        component: &ValidatedComponent,
        prop: &ValidatedProp,
        hint: &str,
        node: Node,
        ctx: &EvalContext,
    ) -> Node {
        let Some(items_schema) = prop
            .schema
            .as_object()
            .and_then(|object| object.get("items"))
            .cloned()
        else {
            return node;
        };
        let elements = match node {
            Node::Array(items) => items,
            Node::Value(Value::Array(items)) => items.into_iter().map(Node::Value).collect(),
            other => return other,
        };
        let mut kept = Vec::with_capacity(elements.len());
        for (index, element) in elements.into_iter().enumerate() {
            if matches!(&element, Node::Value(Value::Null)) {
                kept.push(element);
                continue;
            }
            if schema_matches(self.library, &items_schema, &element) {
                kept.push(element);
            } else {
                let element_ctx = ctx.with_array_element(index);
                let path = element_ctx.error_path.clone();
                let stage = if schema_is_enum_restricted(&items_schema) {
                    DiagnosticStage::Deferred
                } else {
                    DiagnosticStage::Immediate
                };
                self.push_diagnostic_staged(
                    &element_ctx,
                    Diagnostic::new(
                        DiagnosticSource::Parser,
                        codes::TYPE_MISMATCH,
                        format!("array item \"{path}\" does not match schema"),
                    )
                    .with_component(component.name.clone())
                    .with_path(path)
                    .with_hint(hint),
                    stage,
                );
            }
        }
        Node::Array(kept)
    }

    fn compute_orphans(&mut self, entry: &str) -> Vec<String> {
        let mut reachable: HashSet<String> = HashSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        let entry_name = entry.to_owned();
        if reachable.insert(entry_name.clone()) {
            queue.push_back(entry_name);
        }

        for (index, ast) in self.asts.iter().enumerate() {
            if self.last.get(ast.name.as_str()) != Some(&index) {
                continue;
            }
            if matches!(
                ast.kind,
                StatementKind::Query | StatementKind::Mutation | StatementKind::State
            ) {
                let mut references = Vec::new();
                collect_expr_references(&ast.expr, &mut references);
                for reference in references {
                    if reference.starts_with('$') {
                        continue;
                    }
                    if self.last.contains_key(reference.as_str())
                        && reachable.insert(reference.clone())
                    {
                        queue.push_back(reference);
                    }
                }
            }
        }

        while let Some(name) = queue.pop_front() {
            let Some(&index) = self.last.get(name.as_str()) else {
                continue;
            };
            let mut references = Vec::new();
            collect_expr_references(&self.asts[index].expr, &mut references);
            for reference in references {
                if reference.starts_with('$') {
                    continue;
                }
                if self.last.contains_key(reference.as_str()) && reachable.insert(reference.clone())
                {
                    queue.push_back(reference);
                }
            }
        }

        let mut orphans = Vec::new();
        let mut seen = HashSet::new();
        for (index, ast) in self.asts.iter().enumerate() {
            if ast.kind != StatementKind::Value {
                continue;
            }
            if self.last.get(ast.name.as_str()) != Some(&index) {
                continue;
            }
            if reachable.contains(&ast.name) {
                continue;
            }
            if seen.insert(ast.name.clone()) {
                orphans.push(ast.name.clone());
            }
        }
        orphans
    }
}

fn literal_result(literal: &Literal) -> EvalResult {
    EvalResult {
        node: Node::Value(literal_value(literal)),
        unresolved: false,
        absent: false,
        unknown_component: false,
        plan: None,
    }
}

fn resolved_result(node: Node) -> EvalResult {
    EvalResult {
        node,
        unresolved: false,
        absent: false,
        unknown_component: false,
        plan: None,
    }
}

fn absent_result() -> EvalResult {
    EvalResult {
        node: Node::Value(Value::Null),
        unresolved: false,
        absent: true,
        unknown_component: false,
        plan: None,
    }
}

fn unresolved_null_result() -> EvalResult {
    EvalResult {
        node: Node::Value(Value::Null),
        unresolved: true,
        absent: false,
        unknown_component: false,
        plan: None,
    }
}

fn no_action(unresolved: bool) -> EvalResult {
    EvalResult {
        node: Node::Value(Value::Null),
        unresolved,
        absent: false,
        unknown_component: false,
        plan: None,
    }
}

fn step_exceeded_action() -> EvalResult {
    EvalResult {
        node: ops::null_value(),
        unresolved: true,
        absent: false,
        unknown_component: false,
        plan: None,
    }
}

fn collect_action_calls(node: &Node, calls: &mut Vec<ActionCall>) {
    match node {
        Node::Action(action) => calls.extend(action.calls().iter().cloned()),
        Node::Array(items) => {
            for item in items {
                collect_action_calls(item, calls);
            }
        }
        _ => {}
    }
}

fn unwrapped_expr(mut expr: &Expr) -> &Expr {
    while let Expr::Group(inner) = expr {
        expr = inner;
    }
    expr
}

fn state_target_name(expr: &Expr) -> Option<String> {
    match unwrapped_expr(expr) {
        Expr::Reference { name, .. } if name.starts_with('$') => Some(name.clone()),
        _ => None,
    }
}

fn statement_target_name(expr: &Expr) -> Option<String> {
    match unwrapped_expr(expr) {
        Expr::Reference { name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn is_reserved_query_key(key: &str) -> bool {
    key.starts_with("__openui_")
}

fn query_statement_from_ast(ast: &StatementAst) -> Option<QueryStatement> {
    let Expr::Call { target, args, .. } = unwrapped_expr(&ast.expr) else {
        return None;
    };
    let name = match target {
        CallTarget::Component(name) | CallTarget::Function(name) => name.as_str(),
    };
    if name != "Query" {
        return None;
    }
    let args_expr = args.get(1).cloned();
    let mut dependencies = Vec::new();
    if let Some(expr) = &args_expr {
        let mut references = Vec::new();
        collect_expr_references(expr, &mut references);
        for reference in references {
            if reference.starts_with('$') && !dependencies.contains(&reference) {
                dependencies.push(reference);
            }
        }
    }
    Some(QueryStatement {
        name: ast.name.clone(),
        tool: args.first().cloned(),
        args: args_expr,
        defaults: args.get(2).cloned(),
        refresh: args.get(3).cloned(),
        dependencies,
    })
}

fn mutation_statement_from_ast(ast: &StatementAst) -> Option<MutationStatement> {
    let Expr::Call { target, args, .. } = unwrapped_expr(&ast.expr) else {
        return None;
    };
    let name = match target {
        CallTarget::Component(name) | CallTarget::Function(name) => name.as_str(),
    };
    if name != "Mutation" {
        return None;
    }
    Some(MutationStatement {
        name: ast.name.clone(),
        tool: args.first().cloned(),
        args: args.get(1).cloned(),
    })
}

fn optional_expr_equivalent(left: Option<&Expr>, right: Option<&Expr>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => expr_equivalent(left, right),
        _ => false,
    }
}

fn expr_equivalent(left: &Expr, right: &Expr) -> bool {
    match (unwrapped_expr(left), unwrapped_expr(right)) {
        (Expr::Literal(left), Expr::Literal(right)) => left == right,
        (Expr::Array(left), Expr::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|(left, right)| expr_equivalent(left, right))
        }
        (Expr::Object(left), Expr::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|((lk, lv), (rk, rv))| lk == rk && expr_equivalent(lv, rv))
        }
        (
            Expr::Call {
                target: lt,
                args: la,
                ..
            },
            Expr::Call {
                target: rt,
                args: ra,
                ..
            },
        ) => {
            lt == rt
                && la.len() == ra.len()
                && la
                    .iter()
                    .zip(ra.iter())
                    .all(|(left, right)| expr_equivalent(left, right))
        }
        (Expr::Reference { name: left, .. }, Expr::Reference { name: right, .. }) => left == right,
        (
            Expr::Binding {
                name: left_name,
                value: left_value,
            },
            Expr::Binding {
                name: right_name,
                value: right_value,
            },
        ) => left_name == right_name && expr_equivalent(left_value, right_value),
        (Expr::Unary { op: lo, expr: le }, Expr::Unary { op: ro, expr: re }) => {
            lo == ro && expr_equivalent(le, re)
        }
        (
            Expr::Binary {
                op: lo,
                left: ll,
                right: lr,
            },
            Expr::Binary {
                op: ro,
                left: rl,
                right: rr,
            },
        ) => lo == ro && expr_equivalent(ll, rl) && expr_equivalent(lr, rr),
        (
            Expr::Ternary {
                condition: lc,
                then_branch: lt,
                else_branch: le,
            },
            Expr::Ternary {
                condition: rc,
                then_branch: rt,
                else_branch: re,
            },
        ) => expr_equivalent(lc, rc) && expr_equivalent(lt, rt) && expr_equivalent(le, re),
        (
            Expr::Member {
                object: lo,
                field: lf,
            },
            Expr::Member {
                object: ro,
                field: rf,
            },
        ) => lf == rf && expr_equivalent(lo, ro),
        (
            Expr::Index {
                object: lo,
                index: li,
            },
            Expr::Index {
                object: ro,
                index: ri,
            },
        ) => expr_equivalent(lo, ro) && expr_equivalent(li, ri),
        _ => false,
    }
}

fn query_default_expr(expr: &Expr) -> Option<&Expr> {
    match unwrapped_expr(expr) {
        Expr::Call {
            target: CallTarget::Component(name),
            args,
            ..
        } if name == "Query" => args.get(2),
        Expr::Call {
            target: CallTarget::Function(name),
            args,
            ..
        } if name == "Query" => args.get(2),
        _ => None,
    }
}

fn mutation_default_value() -> Value {
    let mut object = Object::with_capacity(3);
    object.insert("status", Value::String("idle".to_owned()));
    object.insert("data", Value::Null);
    object.insert("error", Value::Null);
    Value::Object(object)
}

fn is_null_node(node: &Node) -> bool {
    matches!(node, Node::Value(Value::Null))
}

fn function_param_default(param: &ValidatedProp) -> Option<Value> {
    prop_default(param).and_then(|node| node.to_plain_value())
}

fn is_literal_argument(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) => true,
        Expr::Group(inner) => is_literal_argument(inner),
        Expr::Array(items) => items.iter().all(is_literal_argument),
        Expr::Object(entries) => entries.iter().all(|(_, value)| is_literal_argument(value)),
        _ => false,
    }
}

fn is_action_name(name: &str) -> bool {
    matches!(name, "Set" | "Reset" | "Run" | "ToAssistant" | "OpenUrl")
}

fn each_var_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Literal(Literal::String(name)) => Some(name.clone()),
        Expr::Reference { name, .. } => Some(name.clone()),
        Expr::Group(inner) => each_var_name(inner),
        _ => None,
    }
}

fn binding_target(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Reference { name, .. } if name.starts_with('$') => Some(name.as_str()),
        Expr::Binding { name, .. } => Some(name.as_str()),
        Expr::Group(inner) => binding_target(inner),
        _ => None,
    }
}

fn value_within_nesting_depth(value: &Value) -> bool {
    let mut stack = vec![(value, 0usize)];
    while let Some((value, depth)) = stack.pop() {
        match value {
            Value::Array(items) => {
                if depth >= MAX_JSON_NESTING_DEPTH {
                    return false;
                }
                let child_depth = depth + 1;
                for item in items {
                    stack.push((item, child_depth));
                }
            }
            Value::Object(object) => {
                if depth >= MAX_JSON_NESTING_DEPTH {
                    return false;
                }
                let child_depth = depth + 1;
                for (_, child) in object {
                    stack.push((child, child_depth));
                }
            }
            _ => {}
        }
    }
    true
}

fn drop_value_iteratively(value: Value) {
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(items) => stack.extend(items),
            Value::Object(object) => {
                for (_, child) in object {
                    stack.push(child);
                }
            }
            _ => {}
        }
    }
}

fn literal_value(literal: &Literal) -> Value {
    match literal {
        Literal::Null => Value::Null,
        Literal::Bool(value) => Value::Bool(*value),
        Literal::Number(value) => Value::from_f64(*value),
        Literal::String(value) => Value::String(value.clone()),
    }
}

pub(super) fn collect_expr_references(expr: &Expr, out: &mut Vec<String>) {
    let mut bound = Vec::new();
    collect_expr_references_scoped(expr, &mut bound, out);
}

fn collect_expr_references_scoped(expr: &Expr, bound: &mut Vec<String>, out: &mut Vec<String>) {
    match expr {
        Expr::Reference { name, .. } => {
            if !bound.contains(name) {
                out.push(name.clone());
            }
        }
        Expr::Array(items) => {
            for item in items {
                collect_expr_references_scoped(item, bound, out);
            }
        }
        Expr::Object(entries) => {
            for (_, value) in entries {
                collect_expr_references_scoped(value, bound, out);
            }
        }
        Expr::Call {
            target: CallTarget::Function(function),
            args,
            ..
        } if function == "Each" && args.len() >= 3 => {
            collect_expr_references_scoped(&args[0], bound, out);
            let variable = each_var_name(&args[1]);
            if let Some(variable) = variable {
                bound.push(variable);
            }
            collect_expr_references_scoped(&args[2], bound, out);
            if each_var_name(&args[1]).is_some() {
                bound.pop();
            }
            for argument in args.iter().skip(3) {
                collect_expr_references_scoped(argument, bound, out);
            }
        }
        Expr::Call { args, .. } => {
            for argument in args {
                collect_expr_references_scoped(argument, bound, out);
            }
        }
        Expr::Binding { value, .. } => collect_expr_references_scoped(value, bound, out),
        Expr::Unary { expr, .. } => collect_expr_references_scoped(expr, bound, out),
        Expr::Binary { left, right, .. } => {
            collect_expr_references_scoped(left, bound, out);
            collect_expr_references_scoped(right, bound, out);
        }
        Expr::Ternary {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_expr_references_scoped(condition, bound, out);
            collect_expr_references_scoped(then_branch, bound, out);
            collect_expr_references_scoped(else_branch, bound, out);
        }
        Expr::Member { object, .. } => collect_expr_references_scoped(object, bound, out),
        Expr::Index { object, index } => {
            collect_expr_references_scoped(object, bound, out);
            collect_expr_references_scoped(index, bound, out);
        }
        Expr::Group(inner) => collect_expr_references_scoped(inner, bound, out),
        Expr::Literal(_) => {}
    }
}
