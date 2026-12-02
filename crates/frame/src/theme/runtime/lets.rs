//! `<Let>`: named values written once and read by name in the bindings
//! below them (FastTrackStudios/frame#47, the first step).
//!
//! Inlined before components are placed: each binding and argument that
//! reads a let gets the let's expression in its place, so a page compiles
//! and draws exactly as if the expression were written out at each use.
//! A let inside a component may read `arg.*`; a page's lets reach the
//! arguments its instances are given.

use std::collections::HashMap;

use crate::document::proto::{NodeId, Scene};
use crate::theme::expr::{Expr, Func};
use crate::theme::runtime::compile::Diagnostic;
use crate::theme::runtime::schema::Schema;

/// Names a let may not take: the box, literals.
const RESERVED: &[&str] = &["w", "h", "pw", "ph", "true", "false", "missing"];

/// `scene` with every let inlined, or `None` when it has none.
pub(crate) fn inline(scene: &Scene, schema: &Schema, diags: &mut Vec<Diagnostic>) -> Option<Scene> {
    if scene.nodes.values().all(|n| n.lets.is_empty()) {
        return None;
    }
    let mut out = scene.clone();
    let mut scopes: HashMap<NodeId, Vec<(String, Expr)>> = HashMap::new();
    for id in scene.walk(scene.root) {
        let Some(node) = scene.node(id) else { continue };
        let mut scope = node
            .parent
            .and_then(|p| scopes.get(&p))
            .cloned()
            .unwrap_or_default();
        for l in &node.lets {
            let mut err = |message: String| {
                diags.push(Diagnostic {
                    role: None,
                    node: Some(node.name.clone()),
                    message: format!("<Let name=\"{}\">: {message}", l.name),
                });
            };
            if RESERVED.contains(&l.name.as_str()) || Func::named(&l.name).is_some() {
                err(format!("`{}` is a built-in's name", l.name));
                continue;
            }
            if schema.slot(&l.name).is_some() {
                err(format!("`{}` is a host field's name", l.name));
                continue;
            }
            let mut e = match crate::theme::expr::parse(&l.expr) {
                Ok(e) => e,
                Err(e) => {
                    err(e.to_string());
                    continue;
                }
            };
            let mut parent_box = false;
            e.visit(&mut |x| parent_box |= matches!(x, Expr::PW | Expr::PH));
            if parent_box {
                err("`pw`/`ph` are the bound node's parent's; a let cannot read them".into());
                continue;
            }
            substitute(&mut e, &scope);
            scope.push((l.name.clone(), e));
        }
        if !scope.is_empty()
            && let Some(n) = out.nodes.get_mut(&id)
        {
            for b in &mut n.bind {
                rewrite(&mut b.expr, &scope);
            }
            for a in &mut n.args {
                rewrite(&mut a.expr, &scope);
            }
        }
        if let Some(n) = out.nodes.get_mut(&id) {
            n.lets.clear();
        }
        scopes.insert(id, scope);
    }
    Some(out)
}

/// Every bare name in `e` that is a let in `scope` (the innermost, latest
/// of that name) replaced by its expression.
fn substitute(e: &mut Expr, scope: &[(String, Expr)]) {
    e.substitute_fields(&mut |name| {
        scope
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, e)| e.clone())
    });
}

/// `src` with the lets it reads inlined; left as written when it reads
/// none or does not parse (the compiler reports that).
fn rewrite(src: &mut String, scope: &[(String, Expr)]) {
    let Ok(mut e) = crate::theme::expr::parse(src) else {
        return;
    };
    if !e
        .refs()
        .fields
        .iter()
        .any(|f| scope.iter().any(|(n, _)| n == f))
    {
        return;
    }
    substitute(&mut e, scope);
    *src = e.to_string();
}
