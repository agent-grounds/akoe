//! The three commands on ephor's `PATH`, in the loop world's `bin/`.
//! `bin/akoe-forge` is the command the printed blocks name: it keeps each
//! request and answer, then becomes the built `akoe-forge`, so ephor's
//! timeout still ends the real process, and every answer ephor read is held
//! to ephor's vendored forge schema (§FS-interfaces.3). `bin/akoe` runs the
//! built `akoe` and keeps each envelope `akoe attention` wrote, held to the
//! answer schema (§FS-interfaces.8). `bin/rhei` is a runner that runs nothing
//! and reports no live run, so ephor's work commands are bound.

use std::fs;
use std::path::Path;

use akoe_testkit::Akoed;

/// Writes the three commands into `dir`'s `bin/`, `akoe-forge` and `akoe` running
/// `d`'s builds.
pub(super) fn install(dir: &Path, d: &Akoed) {
    let log = dir.join("forge-log");
    let forge = format!(
        "#!/usr/bin/env bash\n\
         n=\"$(date +%s%N)-$$\"\n\
         printf '%s' \"${{1:-}}\" > '{log}'/\"$n.cmd\"\n\
         cat > '{log}'/\"$n.in\"\n\
         exec > >(tee '{log}'/\"$n.out\") 2> >(tee '{log}'/\"$n.err\" >&2) \
         < '{log}'/\"$n.in\"\n\
         exec '{real}' \"$@\"\n",
        log = log.display(),
        real = d.binaries().forge.display()
    );
    let akoe = format!(
        "#!/usr/bin/env bash\n\
         '{real}' \"$@\"\n\
         code=$?\n\
         if [ \"${{1:-}}\" = attention ] && [ -s \"${{EPHOR_ANSWER:-}}\" ]; then\n\
         \x20 cp \"$EPHOR_ANSWER\" '{log}'/\"$(date +%s%N)-$$.answer\"\n\
         fi\n\
         exit $code\n",
        log = log.display(),
        real = d.binaries().akoe.display()
    );
    let rhei = format!(
        "#!/usr/bin/env bash\n\
         printf '%s\\n' \"$*\" >> '{}'\n\
         case \"${{1:-}}\" in\n\
         \x20 runs) echo '[]' ;;\n\
         \x20 *) exit 0 ;;\n\
         esac\n",
        dir.join("rhei.calls").display()
    );
    for (name, body) in [("akoe-forge", forge), ("akoe", akoe), ("rhei", rhei)] {
        executable(&dir.join("bin").join(name), &body);
    }
}

fn executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
