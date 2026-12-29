//! Python surfaces: pruned `def`, `class`, and class-attribute headers normalized and laid out
//! by the Ruff formatter.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ruff_python_ast as ast;
use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::token::{Token, TokenKind, Tokens};
use ruff_python_ast::{Expr, Stmt};
use ruff_python_formatter::{MagicTrailingComma, PyFormatOptions, format_module_source};
use ruff_python_parser::parse_module;
use ruff_source_file::{LineColumn, LineIndex};
use ruff_text_size::{Ranged, TextRange, TextSize};
use serde::{Deserialize, Serialize};

use super::{Justification, Language, NodeId, Position, Span};

pub(super) struct FileSurface {
    path: PathBuf,
    nodes: Vec<Node>,
}

impl FileSurface {
    /// The surface of `source`, which fails on any syntax error.
    pub(super) fn parse(path: PathBuf, source: &str) -> Result<Self> {
        let parsed = match parse_module(source) {
            Ok(parsed) => parsed,
            Err(error) => {
                let index = LineIndex::from_source_text(source);
                let start: Position = index.line_column(error.location.start(), source).into();
                bail!(
                    "parsing {}:{}:{}: {}",
                    path.display(),
                    start.line,
                    start.column + 1,
                    error.error,
                );
            }
        };
        let mut collector = Collector {
            source: Source {
                text: source,
                tokens: parsed.tokens(),
                index: LineIndex::from_source_text(source),
            },
            nodes: Vec::new(),
            parents: Vec::new(),
            error: None,
        };
        collector.visit_body(&parsed.syntax().body);
        if let Some(error) = collector.error {
            return match error {
                CollectError::Unmodeled(range) => {
                    let start = collector.source.position(range.start());
                    bail!(
                        "parsing {}:{}:{}: the surface model has no form for this IPython escape command",
                        path.display(),
                        start.line,
                        start.column + 1,
                    );
                }
                CollectError::Format(error) => {
                    Err(error).with_context(|| format!("capturing {}", path.display()))
                }
            };
        }
        Ok(Self {
            path,
            nodes: collector.nodes,
        })
    }

    /// The surface of the file at `path` holding `nodes`, in id order, each after its parent.
    pub(super) const fn new(path: PathBuf, nodes: Vec<Node>) -> Self {
        Self { path, nodes }
    }

    pub(super) fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The declarations a change adds or deletes as a whole: every def, every class attribute,
    /// and every class with no nodes inside it. A class holding nodes is no part of its own,
    /// since what it holds is.
    pub(super) fn parts(&self) -> Vec<NodeId> {
        self.nodes
            .iter()
            .filter(|node| match &node.syntax {
                Syntax::Def { .. } | Syntax::Attribute { .. } => true,
                Syntax::Class { .. } => self.children(node.id).next().is_none(),
            })
            .map(|node| node.id)
            .collect()
    }

    /// The declarations of `parts` as Python text in the spec's stub style, in node order,
    /// laid out by the Ruff formatter.
    pub(super) fn declarations(&self, parts: &BTreeSet<NodeId>) -> Result<String> {
        let formatted = format_module_source(&self.text(parts), PyFormatOptions::default())
            .with_context(|| format!("formatting the declarations of {}", self.path.display()))?;
        Ok(formatted.into_code().trim_end().to_owned())
    }

    /// The declaration of node `id` inside the declarations enclosing it, holding every node
    /// inside it.
    pub(super) fn surface(&self, id: NodeId) -> Result<String> {
        let mut parts = BTreeSet::from([id]);
        // Nodes in id order follow their parents.
        for node in &self.nodes {
            if node.parent.is_some_and(|parent| parts.contains(&parent)) {
                parts.insert(node.id);
            }
        }
        self.declarations(&parts)
    }

    pub(super) fn text(&self, parts: &BTreeSet<NodeId>) -> String {
        let selected = self.enclosing(parts);
        let mut out = String::new();
        let top_level = self
            .nodes
            .iter()
            .filter(|node| node.parent.is_none() && selected.contains(&node.id));
        self.block(&mut out, 0, top_level, &selected);
        out
    }

    fn enclosing(&self, parts: &BTreeSet<NodeId>) -> BTreeSet<NodeId> {
        let mut nodes = BTreeSet::new();
        for &part in parts {
            let mut next = Some(part);
            while let Some(id) = next
                && nodes.insert(id)
            {
                next = self.node(id).parent;
            }
        }
        nodes
    }

    /// Prints `node` with the selected nodes it encloses inside it: a function's body
    /// holds them, or is `...` without them, and a class's body holds its selected attributes
    /// and then the others.
    fn declaration(
        &self,
        out: &mut String,
        indent: usize,
        node: &Node,
        selected: &BTreeSet<NodeId>,
    ) {
        let (attributes, children): (Vec<&Node>, Vec<&Node>) = self
            .children(node.id)
            .filter(|child| selected.contains(&child.id))
            .partition(|child| matches!(child.syntax, Syntax::Attribute { .. }));
        let mut children = children.into_iter().peekable();
        push_indent(out, indent);
        out.push_str(Language::Python.comment());
        out.push_str(&node.id.marker());
        out.push('\n');
        match &node.syntax {
            Syntax::Def { decorators, header } => {
                push_decorators(out, indent, decorators);
                push_indent(out, indent);
                out.push_str(header);
                if children.peek().is_none() {
                    out.push_str(" ...\n");
                    return;
                }
                out.push('\n');
                self.block(out, indent + 1, children, selected);
            }
            Syntax::Class { decorators, header } => {
                push_decorators(out, indent, decorators);
                push_indent(out, indent);
                out.push_str(header);
                out.push('\n');
                for attribute in &attributes {
                    self.declaration(out, indent + 1, attribute, selected);
                }
                if attributes.is_empty() && children.peek().is_none() {
                    push_indent(out, indent + 1);
                    out.push_str("...\n");
                } else if !attributes.is_empty() && children.peek().is_some() {
                    out.push('\n');
                }
                self.block(out, indent + 1, children, selected);
            }
            Syntax::Attribute { statement } => {
                push_indent(out, indent);
                out.push_str(statement);
                out.push('\n');
            }
        }
    }

    fn block<'a>(
        &'a self,
        out: &mut String,
        indent: usize,
        nodes: impl Iterator<Item = &'a Node>,
        selected: &BTreeSet<NodeId>,
    ) {
        for (index, node) in nodes.enumerate() {
            if index > 0 {
                // The formatter keeps consecutive stubs together as overloads when the source has
                // no blank line between them.
                out.push('\n');
            }
            self.declaration(out, indent, node, selected);
        }
    }

    /// The node `id` names, which the file holds.
    fn node(&self, id: NodeId) -> &Node {
        let index = self
            .nodes
            .binary_search_by_key(&id, |node| node.id)
            .expect("a file's nodes are in id order and hold their parents");
        &self.nodes[index]
    }

    fn children(&self, id: NodeId) -> impl Iterator<Item = &Node> {
        self.nodes
            .iter()
            .filter(move |node| node.parent == Some(id))
    }

    pub(super) fn list(&self) -> Vec<String> {
        let path = self.path.display();
        let mut names: BTreeMap<NodeId, String> = BTreeMap::new();
        let mut lines = Vec::new();
        for node in &self.nodes {
            let prefix = node.parent.map(|parent| names[&parent].as_str());
            let line = match &node.syntax {
                Syntax::Def { decorators, header } | Syntax::Class { decorators, header } => {
                    let (name, signature) = list_header(header, prefix);
                    names.insert(node.id, name);
                    with_inline_decorators(decorators, &signature)
                }
                Syntax::Attribute { statement } => list_attribute(statement, prefix),
            };
            lines.push(format!("{path}: {line}"));
        }
        lines
    }
}

fn push_indent(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push_str("    ");
    }
}

fn push_decorators(out: &mut String, indent: usize, decorators: &[String]) {
    for decorator in decorators {
        push_indent(out, indent);
        out.push('@');
        out.push_str(decorator);
        out.push('\n');
    }
}

fn join(prefix: Option<&str>, name: &str) -> String {
    prefix.map_or_else(|| name.to_owned(), |prefix| format!("{prefix}.{name}"))
}

fn with_inline_decorators(decorators: &[String], signature: &str) -> String {
    let mut line = String::new();
    for decorator in decorators {
        line.push('@');
        line.push_str(&one_line_expr(decorator));
        line.push(' ');
    }
    line.push_str(signature);
    line
}

fn list_header(header: &str, prefix: Option<&str>) -> (String, String) {
    let stub = format!("{header} ...\n");
    let parsed = parse_module(&stub).expect("captured header is valid Python");
    let name_ident = match parsed.syntax().body.first() {
        Some(Stmt::FunctionDef(node)) => &node.name,
        Some(Stmt::ClassDef(node)) => &node.name,
        _ => unreachable!("captured header parses as def or class"),
    };
    let name = join(prefix, name_ident.as_str());
    let without_colon = header.strip_suffix(':').unwrap_or(header);
    let end = TextSize::try_from(without_colon.len()).expect("header fits in TextSize");
    let tokens = parsed
        .tokens()
        .in_range(TextRange::new(TextSize::from(0), end));
    let signature = collapse_tokens(
        without_colon,
        tokens,
        &[(
            usize::from(name_ident.start()),
            usize::from(name_ident.end()),
            &name,
        )],
    );
    (name, signature)
}

fn list_attribute(statement: &str, prefix: Option<&str>) -> String {
    let parsed = parse_module(statement).expect("captured attribute is valid Python");
    let Some(prefix) = prefix else {
        return collapse_tokens(statement, parsed.tokens(), &[]);
    };
    let qualifier = format!("{prefix}.");
    let mut offsets = Vec::new();
    match parsed.syntax().body.first() {
        Some(Stmt::AnnAssign(node)) => collect_target_offsets(&node.target, &mut offsets),
        Some(Stmt::Assign(node)) => {
            for target in &node.targets {
                collect_target_offsets(target, &mut offsets);
            }
        }
        Some(Stmt::TypeAlias(node)) => collect_target_offsets(&node.name, &mut offsets),
        _ => {}
    }
    offsets.sort_unstable();
    let edits: Vec<(usize, usize, &str)> = offsets
        .into_iter()
        .map(|offset| (offset, offset, qualifier.as_str()))
        .collect();
    collapse_tokens(statement, parsed.tokens(), &edits)
}

fn collect_target_offsets(target: &Expr, offsets: &mut Vec<usize>) {
    match target {
        Expr::Tuple(node) => {
            for elt in &node.elts {
                collect_target_offsets(elt, offsets);
            }
        }
        Expr::List(node) => {
            for elt in &node.elts {
                collect_target_offsets(elt, offsets);
            }
        }
        Expr::Starred(node) => collect_target_offsets(&node.value, offsets),
        _ => offsets.push(usize::from(target.start())),
    }
}

fn one_line_expr(expr: &str) -> String {
    let parsed = parse_module(expr).expect("captured decorator is valid Python");
    collapse_tokens(expr, parsed.tokens(), &[])
}

/// Renders `source` on one line, applying byte-range `edits` (sorted, non-overlapping), escaping
/// newlines inside string literals, collapsing layout line breaks, and dropping trailing commas
/// inserted by multiline wrapping.
fn collapse_tokens(source: &str, tokens: &[Token], edits: &[(usize, usize, &str)]) -> String {
    // Filter out newline/indent tokens so adjacent significant tokens are easy to inspect.
    let significant: Vec<&Token> = tokens
        .iter()
        .filter(|token| {
            !matches!(
                token.kind(),
                TokenKind::Newline
                    | TokenKind::NonLogicalNewline
                    | TokenKind::Indent
                    | TokenKind::Dedent
                    | TokenKind::EndOfFile
                    | TokenKind::Comment
            )
        })
        .collect();

    let mut out = String::with_capacity(source.len());
    let mut edit_index = 0;

    for (index, token) in significant.iter().enumerate() {
        let start = usize::from(token.start());
        let end = usize::from(token.end());

        // Drop a trailing comma that precedes a line break before `)`, `]`, or `}`.
        if token.kind() == TokenKind::Comma
            && let Some(next) = significant.get(index + 1)
            && matches!(
                next.kind(),
                TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace
            )
            && source[end..usize::from(next.start())].contains(['\n', '\r'])
        {
            continue;
        }

        if let Some(prev) = index.checked_sub(1).map(|prev| significant[prev]) {
            let gap = &source[usize::from(prev.end())..start];
            if gap.contains(['\n', '\r']) {
                let suppress = matches!(
                    prev.kind(),
                    TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace
                ) || matches!(
                    token.kind(),
                    TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace
                );
                if !suppress {
                    out.push(' ');
                }
            } else {
                out.push_str(gap);
            }
        }

        // Apply any edits at or inside this token's span.
        let mut cursor = start;
        while edit_index < edits.len() && edits[edit_index].0 < start {
            edit_index += 1;
        }
        let mut applied_full = false;
        while edit_index < edits.len() && edits[edit_index].0 <= end {
            let (edit_start, edit_end, replacement) = edits[edit_index];
            if edit_start == end && edit_end == end {
                break;
            }
            if edit_start > cursor {
                push_token_slice(&mut out, token.kind(), &source[cursor..edit_start]);
            }
            out.push_str(replacement);
            cursor = edit_end;
            edit_index += 1;
            if cursor >= end {
                applied_full = true;
                break;
            }
        }
        if !applied_full && cursor < end {
            push_token_slice(&mut out, token.kind(), &source[cursor..end]);
        }
    }

    out
}

fn push_token_slice(out: &mut String, kind: TokenKind, slice: &str) {
    if matches!(
        kind,
        TokenKind::String | TokenKind::FStringMiddle | TokenKind::TStringMiddle
    ) {
        for ch in slice.chars() {
            match ch {
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                ch => out.push(ch),
            }
        }
    } else {
        out.push_str(slice);
    }
}

/// A captured part of the surface. The capture's JSON maps it by an id of the capture's own and
/// lists it among its parent's children, so the JSON holds neither its id nor its parent.
#[derive(Serialize, Deserialize)]
pub(super) struct Node {
    #[serde(skip)]
    pub(super) id: NodeId,
    #[serde(skip)]
    pub(super) parent: Option<NodeId>,
    /// The node's justification, which the capture's JSON keeps beside its nodes.
    #[serde(skip)]
    pub(super) justification: Option<Justification>,
    span: Span,
    #[serde(flatten)]
    syntax: Syntax,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Syntax {
    Def {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        decorators: Vec<String>,
        header: String,
    },
    Class {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        decorators: Vec<String>,
        header: String,
    },
    Attribute {
        statement: String,
    },
}

enum CollectError {
    /// An `IPython` escape command, which Ruff parses only outside module mode.
    Unmodeled(TextRange),
    Format(anyhow::Error),
}

/// One source's text, tokens, and line index.
struct Source<'src> {
    text: &'src str,
    tokens: &'src Tokens,
    index: LineIndex,
}

impl From<LineColumn> for Position {
    fn from(location: LineColumn) -> Self {
        Self {
            line: location.line.get(),
            column: location.column.to_zero_indexed(),
        }
    }
}

struct Collector<'src> {
    source: Source<'src>,
    nodes: Vec<Node>,
    /// Captured nodes enclosing the current statement, innermost last.
    parents: Vec<NodeId>,
    /// The first error encountered while capturing.
    error: Option<CollectError>,
}

impl Collector<'_> {
    fn fail(&mut self, error: CollectError) {
        self.error.get_or_insert(error);
    }

    fn capture(
        &mut self,
        range: TextRange,
        syntax: Result<Syntax, CollectError>,
        descend: impl FnOnce(&mut Self),
    ) {
        let syntax = match syntax {
            Ok(syntax) => syntax,
            Err(error) => {
                self.fail(error);
                return;
            }
        };
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            id,
            parent: self.parents.last().copied(),
            justification: None,
            span: self.source.span(range),
            syntax,
        });
        self.parents.push(id);
        descend(self);
        self.parents.pop();
    }
}

// Each statement kind is listed, so any kind added after this code fails to compile instead of
// passing unwalked.
impl<'a> StatementVisitor<'a> for Collector<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::FunctionDef(node) => {
                let syntax = self.source.function(node);
                self.capture(node.range, syntax, |collector| walk_stmt(collector, stmt));
            }
            Stmt::ClassDef(node) => {
                let syntax = self.source.class(node);
                self.capture(node.range, syntax, |collector| {
                    for stmt in &node.body {
                        match collector.source.attribute(stmt) {
                            Ok(Some(syntax)) => collector.capture(stmt.range(), Ok(syntax), |_| {}),
                            Ok(None) => collector.visit_stmt(stmt),
                            Err(error) => collector.fail(error),
                        }
                    }
                });
            }
            Stmt::IpyEscapeCommand(node) => self.fail(CollectError::Unmodeled(node.range)),
            Stmt::Return(_)
            | Stmt::Delete(_)
            | Stmt::TypeAlias(_)
            | Stmt::Assign(_)
            | Stmt::AugAssign(_)
            | Stmt::AnnAssign(_)
            | Stmt::For(_)
            | Stmt::While(_)
            | Stmt::If(_)
            | Stmt::With(_)
            | Stmt::Match(_)
            | Stmt::Raise(_)
            | Stmt::Try(_)
            | Stmt::Assert(_)
            | Stmt::Import(_)
            | Stmt::ImportFrom(_)
            | Stmt::Global(_)
            | Stmt::Nonlocal(_)
            | Stmt::Expr(_)
            | Stmt::Pass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_) => walk_stmt(self, stmt),
        }
    }
}

impl Source<'_> {
    fn position(&self, offset: TextSize) -> Position {
        self.index.line_column(offset, self.text).into()
    }

    fn span(&self, range: TextRange) -> Span {
        Span {
            start: self.position(range.start()),
            end: self.position(range.end()),
        }
    }

    fn function(&self, node: &ast::StmtFunctionDef) -> Result<Syntax, CollectError> {
        let (decorators, header) = self.header(
            &node.decorator_list,
            node.start(),
            fn_before_colon(node),
            |kind| matches!(kind, TokenKind::Async | TokenKind::Def),
        )?;
        Ok(Syntax::Def { decorators, header })
    }

    fn class(&self, node: &ast::StmtClassDef) -> Result<Syntax, CollectError> {
        let (decorators, header) = self.header(
            &node.decorator_list,
            node.start(),
            class_before_colon(node),
            |kind| kind == TokenKind::Class,
        )?;
        Ok(Syntax::Class { decorators, header })
    }

    /// Slices the decorators and header up through its `:`, strips comments, and formats as a
    /// canonical stub with Ruff so surface diffs ignore formatting and comment changes.
    fn header(
        &self,
        decorators: &[ast::Decorator],
        node_start: TextSize,
        before_colon: TextSize,
        is_keyword: fn(TokenKind) -> bool,
    ) -> Result<(Vec<String>, String), CollectError> {
        let keyword_start = decorators.last().map_or(node_start, |last| {
            self.tokens
                .after(last.end())
                .iter()
                .find(|token| is_keyword(token.kind()))
                .expect("def/class keyword follows decorators")
                .start()
        });
        let colon_end = self
            .tokens
            .after(before_colon)
            .iter()
            .find(|token| token.kind() == TokenKind::Colon)
            .expect("def/class header ends with `:`")
            .end();

        let mut stub = String::new();
        for decorator in decorators {
            stub.push_str(&self.strip_comments(decorator.range()));
            stub.push('\n');
        }
        stub.push_str(&self.strip_comments(TextRange::new(keyword_start, colon_end)));
        stub.push_str(" ...\n");

        let formatted = format_canonical(&stub)?;
        let parsed = parse_module(&formatted)
            .map_err(|error| CollectError::Format(anyhow::anyhow!("{error}")))?;
        let (fmt_decorators, fmt_start, fmt_before_colon) = match parsed.syntax().body.first() {
            Some(Stmt::FunctionDef(node)) => {
                (&node.decorator_list, node.start(), fn_before_colon(node))
            }
            Some(Stmt::ClassDef(node)) => {
                (&node.decorator_list, node.start(), class_before_colon(node))
            }
            _ => unreachable!("formatted stub parses as def or class"),
        };

        let fmt_keyword_start = fmt_decorators.last().map_or(fmt_start, |last| {
            parsed
                .tokens()
                .after(last.end())
                .iter()
                .find(|token| is_keyword(token.kind()))
                .expect("formatted def/class keyword follows decorators")
                .start()
        });
        let fmt_colon_end = parsed
            .tokens()
            .after(fmt_before_colon)
            .iter()
            .find(|token| token.kind() == TokenKind::Colon)
            .expect("formatted def/class header ends with `:`")
            .end();

        let decorators = fmt_decorators
            .iter()
            .map(|decorator| formatted[decorator.expression.range()].to_owned())
            .collect();
        let header = formatted[TextRange::new(fmt_keyword_start, fmt_colon_end)].to_owned();
        Ok((decorators, header))
    }

    /// The attribute `stmt` declares directly in a class body, if it declares one.
    fn attribute(&self, stmt: &Stmt) -> Result<Option<Syntax>, CollectError> {
        match stmt {
            Stmt::AnnAssign(_) | Stmt::Assign(_) | Stmt::TypeAlias(_) => {
                let raw = format!("{}\n", self.strip_comments(stmt.range()));
                let formatted = format_canonical(&raw)?;
                Ok(Some(Syntax::Attribute {
                    statement: formatted.trim_end().to_owned(),
                }))
            }
            Stmt::IpyEscapeCommand(node) => Err(CollectError::Unmodeled(node.range)),
            Stmt::FunctionDef(_)
            | Stmt::ClassDef(_)
            | Stmt::Return(_)
            | Stmt::Delete(_)
            | Stmt::AugAssign(_)
            | Stmt::For(_)
            | Stmt::While(_)
            | Stmt::If(_)
            | Stmt::With(_)
            | Stmt::Match(_)
            | Stmt::Raise(_)
            | Stmt::Try(_)
            | Stmt::Assert(_)
            | Stmt::Import(_)
            | Stmt::ImportFrom(_)
            | Stmt::Global(_)
            | Stmt::Nonlocal(_)
            | Stmt::Expr(_)
            | Stmt::Pass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_) => Ok(None),
        }
    }

    /// The source text of `range` with comment tokens removed.
    fn strip_comments(&self, range: TextRange) -> String {
        let mut out = String::with_capacity(usize::from(range.len()));
        let mut cursor = range.start();
        for token in self.tokens.in_range(range) {
            if token.kind() == TokenKind::Comment {
                out.push_str(&self.text[TextRange::new(cursor, token.start())]);
                cursor = token.end();
            }
        }
        out.push_str(&self.text[TextRange::new(cursor, range.end())]);
        out
    }
}

fn fn_before_colon(node: &ast::StmtFunctionDef) -> TextSize {
    node.returns
        .as_deref()
        .map_or_else(|| node.parameters.end(), Ranged::end)
}

fn class_before_colon(node: &ast::StmtClassDef) -> TextSize {
    node.arguments.as_deref().map_or_else(
        || {
            node.type_params
                .as_deref()
                .map_or_else(|| node.name.end(), Ranged::end)
        },
        Ranged::end,
    )
}

fn format_canonical(source: &str) -> Result<String, CollectError> {
    let options = PyFormatOptions::default().with_magic_trailing_comma(MagicTrailingComma::Ignore);
    let printed = format_module_source(source, options)
        .map_err(|error| CollectError::Format(error.into()))?;
    Ok(printed.into_code())
}
