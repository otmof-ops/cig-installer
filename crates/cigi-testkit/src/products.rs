// SPDX-FileCopyrightText: 2026 Jay Taylor (https://github.com/otmof-ops/cig-installer)
// SPDX-License-Identifier: FSL-1.1-ALv2
//! Fake products: a `cig` shell script, a `cigo` tarball, a `cigcompile` script and a `ciginstaller`
//! tarball, each published with a real `.sha256` sidecar, plus the faults a test can inject.

use crate::sha256_hex;
use crate::tarball::TarGz;

/// `linux-x86_64` style name of the machine running the tests (what `Target::host()` gives).
pub fn host_target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn exe_suffix() -> &'static str {
    if std::env::consts::OS == "windows" {
        ".exe"
    } else {
        ""
    }
}

/// The published file name of a product's asset for this machine (section 6.1's templates).
pub fn asset_name(tool: &str, version: &str) -> String {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    match tool {
        "cigo" => format!("cig-orchestrator-v{version}.tar.gz"),
        "ciginstaller" => format!("ciginstaller-v{version}-{os}-{arch}.tar.gz"),
        // CigarScript's release packs `cigar` and `cigar-lsp` in one archive per machine
        "cigar" => format!("cigar-v{version}-{os}-{arch}.tar.gz"),
        other => format!("{other}-v{version}-{os}-{arch}{}", exe_suffix()),
    }
}

/// How a product's published files are made wrong.
#[derive(Debug, Clone, Default)]
pub(crate) struct Faults {
    pub corrupt_asset: bool,
    pub bad_sidecar: bool,
    pub missing_sidecar: bool,
    pub truncate: bool,
    pub zip_slip: bool,
}

/// One fake product version. Built by `Fixture::product`; methods chain.
#[derive(Debug, Clone)]
pub struct ProductBuilder {
    pub tool: String,
    pub version: String,
    pub(crate) faults: Faults,
    pub(crate) requires: Option<String>,
    pub(crate) license: Option<String>,
    pub(crate) yanked: Option<String>,
    pub(crate) dry_run_output: Option<String>,
    pub(crate) selfcheck_fails: bool,
    pub(crate) shell: String,
    pub(crate) extra_files: Vec<(String, Vec<u8>)>,
    /// For `cigar`: skip `bin/cigar-lsp` in the archive (an older release with no language server).
    pub(crate) without_lsp: bool,
}

/// A product ready to publish: the bytes as served, and what the manifest will claim.
#[derive(Debug, Clone)]
pub(crate) struct Built {
    pub name: String,
    /// Bytes put in `releases/` (after any fault).
    pub served: Vec<u8>,
    /// What the manifest says: digest and size of the *intended* bytes.
    pub sha256: String,
    pub size: u64,
    /// `None` for `missing_sidecar`.
    pub sidecar: Option<String>,
}

/// What the fake cigo says to `cigo __lower`, the step the installer runs after a transaction
/// (cig-orchestrator#142): what a cigo from before that step says to a command it does not know.
/// A test's own lines ([`ProductBuilder::shell`]) run first and may answer instead.
const OLDER_CIGO_LOWER: &str = "if [ \"$1\" = \"__lower\" ]; then echo 'error: unknown command `__lower`; `cigo help` lists them' >&2; exit 2; fi\n";

impl ProductBuilder {
    pub(crate) fn new(tool: &str, version: &str) -> ProductBuilder {
        ProductBuilder {
            tool: tool.into(),
            version: version.into(),
            faults: Faults::default(),
            requires: None,
            license: None,
            yanked: None,
            dry_run_output: None,
            selfcheck_fails: false,
            shell: String::new(),
            extra_files: Vec::new(),
            without_lsp: false,
        }
    }

    /// One byte of the published asset is changed after the manifest and sidecar were computed:
    /// same size, wrong digest (E1821).
    pub fn corrupt_asset(&mut self) -> &mut Self {
        self.faults.corrupt_asset = true;
        self
    }
    /// The product's own `.sha256` names another digest; the manifest is right (E1827).
    pub fn bad_sidecar(&mut self) -> &mut Self {
        self.faults.bad_sidecar = true;
        self
    }
    /// No `.sha256` is published (E1827).
    pub fn missing_sidecar(&mut self) -> &mut Self {
        self.faults.missing_sidecar = true;
        self
    }
    /// The published asset is cut to half its length; manifest and sidecar describe the whole (E1821, size).
    pub fn truncate(&mut self) -> &mut Self {
        self.faults.truncate = true;
        self
    }
    /// An archive product carries a `../` entry. Manifest and sidecar describe the malicious archive
    /// truthfully, so it passes every digest and is stopped by `unpack_tar_gz` (E1826).
    pub fn zip_slip(&mut self) -> &mut Self {
        self.faults.zip_slip = true;
        self
    }
    /// Listed in the manifest's `[yanked]` as `"<tool> <version>"`.
    pub fn yank(&mut self, reason: &str) -> &mut Self {
        self.yanked = Some(reason.into());
        self
    }
    /// `[product.<tool>."<version>"] license = "<spdx>"`: the license the manifest states for the build.
    pub fn license(&mut self, spdx: &str) -> &mut Self {
        self.license = Some(spdx.to_string());
        self
    }
    /// `[product.<tool>."<version>"] requires = { <tool> = "<range>" }`; give `"cig", ">=1.16.1, <2"`.
    pub fn requires(&mut self, tool: &str, range: &str) -> &mut Self {
        let r = format!("{tool} = \"{range}\"");
        self.requires = Some(match self.requires.take() {
            Some(prev) => format!("{prev}, {r}"),
            None => r,
        });
        self
    }
    /// What the fake `cig` prints for any invocation with `--dry-run` (the trial compares this).
    pub fn dry_run_output(&mut self, text: &str) -> &mut Self {
        self.dry_run_output = Some(text.into());
        self
    }
    /// The fake `ciginstaller`'s `__selfcheck` exits 1.
    pub fn selfcheck_fails(&mut self) -> &mut Self {
        self.selfcheck_fails = true;
        self
    }
    /// Lines of `sh` the fake tool runs first, before it answers anything else (`cig`, `cigcompile`
    /// and `cigo`): a test makes it answer `__doctor`, or record that a subcommand was called.
    pub fn shell(&mut self, lines: &str) -> &mut Self {
        self.shell.push_str(lines);
        self.shell.push('\n');
        self
    }
    /// A fake `cig-cherry` built for `cig`: it requires exactly that cig, answers `--versions`
    /// as the real one does (`cig-cherry <v>`, then `cigscript <cig>`), and for `bodies` copies
    /// standard input to standard output byte for byte and then ends as its last argument says:
    /// `--exit <n>` with that status, `--signal <n>` by that signal on itself. It names every
    /// program by its path, so it runs with an empty environment.
    pub fn cherry_for(&mut self, cig: &str) -> &mut Self {
        self.requires("cig", &format!("={cig}"));
        let v = self.version.clone();
        self.shell(&format!(
            "if [ \"$1\" = \"--versions\" ]; then echo \"cig-cherry {v}\"; echo \"cigscript {cig}\"; exit 0; fi\n\
             if [ \"$1\" = \"bodies\" ]; then /bin/cat; \
             if [ \"$2\" = \"--exit\" ]; then exit \"$3\"; fi; \
             if [ \"$2\" = \"--signal\" ]; then kill -\"$3\" $$; fi; exit 0; fi"
        ))
    }
    /// The fake tool answers `<tool> __doctor --json` with `json` and exits 0. Without this the
    /// fake has no `__doctor`: it echoes its arguments, which is not JSON.
    pub fn doctor_json(&mut self, json: &str) -> &mut Self {
        let line = format!(
            "if [ \"$1\" = \"__doctor\" ]; then cat <<'CIGI_DOCTOR_EOF'\n{json}\nCIGI_DOCTOR_EOF\nexit 0; fi"
        );
        self.shell(&line)
    }
    /// An extra file in an archive product (path inside the top directory).
    pub fn file(&mut self, path: &str, bytes: &[u8]) -> &mut Self {
        self.extra_files.push((path.into(), bytes.to_vec()));
        self
    }

    pub fn asset_name(&self) -> String {
        asset_name(&self.tool, &self.version)
    }

    pub fn is_archive(&self) -> bool {
        matches!(self.tool.as_str(), "cigo" | "ciginstaller" | "cigar")
    }

    fn cig_script(&self) -> Vec<u8> {
        let v = &self.version;
        let dry = match &self.dry_run_output {
            Some(t) => format!(
                "case \" $* \" in *\" --dry-run \"*) printf '%s\\n' '{}'; exit \"${{FAKE_EXIT:-0}}\" ;; esac\n",
                t.replace('\'', "'\\''")
            ),
            None => String::new(),
        };
        format!(
            "#!/bin/sh\n# fake {tool} {v} (cigi-testkit)\nif [ \"$1\" = \"--version\" ] || [ \"$1\" = \"version\" ]; then echo \"{tool} {v}\"; exit 0; fi\n{pre}{dry}echo \"{tool} {v} args=$* carton=${{CIGI_CARTON:-}}\"\nexit \"${{FAKE_EXIT:-0}}\"\n",
            pre = self.shell,
            tool = self.tool
        )
        .into_bytes()
    }

    fn archive(&self) -> Vec<u8> {
        let v = &self.version;
        let mut t = TarGz::new();
        if self.faults.zip_slip {
            t.file("x/ok.txt", b"fine", false);
            t.raw_file("x/../../escape.txt", b"owned", None);
            return t.finish();
        }
        match self.tool.as_str() {
            "cigar" => {
                // as CigarScript's release.yml packs it: bin/ at the top, no folder above it
                t.dir("bin/");
                t.file("bin/cigar", &self.cig_script(), true);
                if !self.without_lsp {
                    t.file(
                        "bin/cigar-lsp",
                        format!(
                            "#!/bin/sh\n{}echo \"cigar-lsp {v} args=$*\"\nexit \"${{FAKE_EXIT:-0}}\"\n",
                            self.shell
                        )
                        .as_bytes(),
                        true,
                    );
                }
                for (p, b) in &self.extra_files {
                    t.file(p, b, false);
                }
            }
            "cigo" => {
                let top = format!("cig-orchestrator-v{v}");
                t.dir(&format!("{top}/"));
                t.file(
                    &format!("{top}/bin/cigo"),
                    format!("#!/bin/sh\n{}{OLDER_CIGO_LOWER}echo \"cigo {v} uses $(cig --version)\"\nexit \"${{FAKE_EXIT:-0}}\"\n", self.shell).as_bytes(),
                    true,
                );
                t.file(
                    &format!("{top}/orchestrate.cig"),
                    format!("# orchestrate for cigo {v}\n").as_bytes(),
                    false,
                );
                // identical bytes in every version, so store dedup is measurable
                t.file(&format!("{top}/LICENSE"), b"Apache-2.0 (fixture)\n", false);
                t.file(
                    &format!("{top}/docs/a.md"),
                    b"# fixture docs, the same in every version\n",
                    false,
                );
                for (p, b) in &self.extra_files {
                    t.file(&format!("{top}/{p}"), b, false);
                }
            }
            _ => {
                let check = if self.selfcheck_fails {
                    "exit 1"
                } else {
                    "echo \"ciginstaller $VER\"; exit 0"
                };
                t.file(
                    "ciginstaller",
                    format!(
                        "#!/bin/sh\nVER={v}\nif [ \"$1\" = \"__selfcheck\" ]; then {check}; fi\necho \"ciginstaller $VER args=$*\"\n"
                    )
                    .as_bytes(),
                    true,
                );
                t.file(
                    "cigi-shim",
                    // the same in every version; a test that sets CIGI_FAKE_SHIM_LOG reads there
                    // which name it was started under and with what
                    b"#!/bin/sh\n# fixture shim object, the same in every version\nif [ -n \"${CIGI_FAKE_SHIM_LOG:-}\" ]; then printf '%s %s\\n' \"${0##*/}\" \"$*\" >> \"$CIGI_FAKE_SHIM_LOG\"; fi\nexit 0\n",
                    true,
                );
                for (p, b) in &self.extra_files {
                    t.file(p, b, false);
                }
            }
        }
        t.finish()
    }

    /// The intended (fault-free) bytes of the asset.
    pub(crate) fn intended_bytes(&self) -> Vec<u8> {
        if self.is_archive() {
            self.archive()
        } else {
            self.cig_script()
        }
    }

    pub(crate) fn build(&self) -> Built {
        let name = self.asset_name();
        // zip_slip describes the malicious archive truthfully; every other fault lies about the served bytes
        let intended = self.intended_bytes();
        let sha256 = sha256_hex(&intended);
        let size = intended.len() as u64;
        let mut served = intended.clone();
        if self.faults.corrupt_asset {
            if let Some(b) = served.last_mut() {
                *b ^= 0x01;
            }
            if served.is_empty() {
                served.push(1);
            }
        }
        if self.faults.truncate {
            served.truncate(intended.len() / 2);
        }
        let sidecar = if self.faults.missing_sidecar {
            None
        } else if self.faults.bad_sidecar {
            Some(format!("{}  {name}\n", sha256_hex(b"some other file")))
        } else {
            Some(format!("{sha256}  {name}\n"))
        };
        Built {
            name,
            served,
            sha256,
            size,
            sidecar,
        }
    }
}
