//! Existing packs load unchanged: every pack named in
//! `FRAME_COMPAT_PACKS` (folders of `.frame` files, `:`-separated, the
//! first the base the others are layered over, as a host layers them)
//! parses, compiles and draws each page at the size it was drawn at.
//!
//! Studio's packs carry their own licence and live in their own
//! repositories, so they are not kept here: `just compat` fetches them
//! (Studio's FTS pack from a Studio checkout, the Ableton and Pro Tools
//! packs at Studio's pins) and runs this. Unset, the test says so and
//! passes.

use std::path::{Path, PathBuf};

use frame::theme::runtime::{Recording, Schema, Theme, Value};

fn frames(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && p.file_name().is_some_and(|n| n != ".git") {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "frame") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Every field any binding or argument reads, as one static schema: the
/// host's own schema is the host's, so this asks only that the pages
/// compile against the fields they name.
fn schema_for(sources: &[(String, String)]) -> Schema {
    let mut names = std::collections::BTreeSet::new();
    for (label, src) in sources {
        let scene = frame::document::text::parse(src, Default::default())
            .unwrap_or_else(|e| panic!("{label} does not parse: {e}"));
        for node in scene.nodes.values() {
            let exprs = node
                .bind
                .iter()
                .map(|b| b.expr.as_str())
                .chain(node.args.iter().map(|a| a.expr.as_str()));
            for e in exprs {
                if let Ok(e) = frame::theme::expr::parse(e) {
                    names.extend(e.refs().fields);
                }
            }
        }
    }
    // Component arguments read as `arg.name` are the component's own.
    names
        .into_iter()
        .filter(|n| !n.starts_with("arg."))
        .fold(Schema::new(), |s, n| s.field(&n))
}

/// Each page's recording at its drawn size, hashed: with
/// `FRAME_COMPAT_OUT` set, written there (one file per pack) so two
/// commits' outputs can be compared line for line.
fn digest(rec: &Recording) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{rec:?}").hash(&mut h);
    h.finish()
}

fn load(dirs: &[PathBuf]) -> (Theme, usize) {
    let sources: Vec<(String, String)> = dirs
        .iter()
        .flat_map(|d| frames(d))
        .map(|p| {
            (
                p.display().to_string(),
                std::fs::read_to_string(&p).expect("reads"),
            )
        })
        .collect();
    assert!(!sources.is_empty(), "no .frame files in {dirs:?}");
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(l, s)| (l.as_str(), s.as_str()))
        .collect();
    let theme = Theme::from_sources(&refs, schema_for(&sources), None).unwrap_or_else(|d| {
        panic!(
            "{dirs:?} does not compile:\n{}",
            d.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    let mut drawn = 0;
    let mut lines = Vec::new();
    let mut roles: Vec<String> = theme.roles().map(str::to_owned).collect();
    roles.sort();
    for role in roles {
        let size = theme.authored_size(&role).expect("a role");
        let fields: Vec<Value> = Vec::new();
        let mut rec = Recording::new();
        assert!(theme.record(&role, size, &fields, &mut rec, kurbo::Affine::IDENTITY));
        theme.live(&role, size, &fields, &mut rec, kurbo::Affine::IDENTITY);
        lines.push(format!("{role} {:016x} {}", digest(&rec), rec.len()));
        drawn += 1;
    }
    if let Ok(out) = std::env::var("FRAME_COMPAT_OUT") {
        let name = dirs
            .last()
            .and_then(|d| d.file_name())
            .map_or("pack".into(), |n| n.to_string_lossy().into_owned());
        std::fs::create_dir_all(&out).expect("out dir");
        std::fs::write(
            Path::new(&out).join(format!("{name}.txt")),
            lines.join("\n") + "\n",
        )
        .expect("writes");
    }
    (theme, drawn)
}

#[test]
fn existing_packs_load_unchanged() {
    let Ok(list) = std::env::var("FRAME_COMPAT_PACKS") else {
        eprintln!("FRAME_COMPAT_PACKS unset: no packs checked (`just compat` sets it)");
        return;
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(&list).collect();
    let (base, rest) = dirs.split_first().expect("at least the base pack");
    let (_, n) = load(std::slice::from_ref(base));
    eprintln!("{}: {n} pages", base.display());
    for pack in rest {
        let (_, n) = load(&[base.clone(), pack.clone()]);
        eprintln!("{} over the base: {n} pages", pack.display());
    }
}
