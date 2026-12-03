//! The shaders, and what a test reads out of them.
//!
//! Test only. What the renderer actually compiles is
//! [`crate::renderer::mesh_source`], which does the multisampling
//! substitution; this is the same file read as text, so no number here can
//! disagree with the one that ships.
//!
//! **Why it is one module.** Twenty numbers in the mesh shader are also
//! written in Rust, and one more in the shadow shader. Four modules own them:
//! `contact` has eight, `shadow` eight, `lighting` four and `text` one.
//! `contact` and `text` had each written their own parsing for it, and
//! `shadow` had written a third for the shader's face table while leaving its
//! own eight numbers unchecked. Reading a `const` out of a shader is the
//! thing worth having once. What each number means stays with the module that
//! owns it, which is why there is no table of them here.

/// The mesh shader. Everything drawn goes through it.
pub(crate) const MESH: &str = include_str!("../res/shaders/mesh.wgsl");

/// The depth-only shader a light draws the scene with.
pub(crate) const SHADOW: &str = include_str!("../res/shaders/shadow.wgsl");

/// A ray against a list of boxes, per spec 0098.
pub(crate) const TRACE: &str = include_str!("../res/shaders/trace.wgsl");

/// What a shader's `const NAME` reads, as the type Rust holds it in.
///
/// Panics rather than returning an option, because every caller is a test and
/// a missing constant is a shader that has been renamed out from under one.
pub(crate) fn says<T>(shader: &str, name: &str) -> T
where
    T: std::str::FromStr,
{
    let at = shader
        .find(&format!("const {}:", name))
        .unwrap_or_else(|| panic!("{} is not declared in this shader", name));
    let line = shader[at..].lines().next().unwrap();

    // `const MAX_POINT_LIGHTS: u32 = 64u;` is the widest case: a suffix WGSL
    // wants on an integer literal and Rust does not write.
    let value = line
        .rsplit('=')
        .next()
        .unwrap()
        .trim()
        .trim_end_matches(';')
        .trim()
        .trim_end_matches('u');

    value.parse().unwrap_or_else(|_| {
        panic!(
            "{} reads {} in the shader, which is not a number of the type \
             asked for",
            name, value
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The shader with its prose taken off, so that a comment naming
    /// `textureSample` is not read as a call to it. This file argues with
    /// itself at length and most mentions of these functions are in the
    /// argument.
    fn code_only(shader: &str) -> String {
        shader
            .lines()
            .map(|line| match line.find("//") {
                Some(at) => &line[..at],
                None => line,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Every top-level function in the shader: its name, whether it is a
    /// fragment entry point, and its body.
    fn functions(code: &str) -> Vec<(String, bool, String)> {
        let mut found = Vec::new();
        let mut entry = false;

        for (at, _) in code.match_indices('\n') {
            let rest = &code[at + 1..];

            if rest.starts_with("@fragment") {
                entry = true;
                continue;
            }
            if !rest.starts_with("fn ") {
                if !rest.trim().is_empty() {
                    entry = false;
                }
                continue;
            }

            let name = rest[3..]
                .split('(')
                .next()
                .unwrap_or_default()
                .trim()
                .to_string();

            let open = match rest.find('{') {
                Some(open) => open,
                None => continue,
            };
            let mut depth = 0usize;
            let mut end = open;
            for (step, c) in rest[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + step;
                            break;
                        }
                    }
                    _ => {}
                }
            }

            found.push((name, entry, rest[open..end].to_string()));
            entry = false;
        }

        found
    }

    /// Whether a body reads a screen derivative itself. `dpdx` and its coarse
    /// and fine spellings are derivatives outright, `fwidth` is both of them
    /// added, and a `textureSample` with no level picks its mip from them.
    /// The spellings that take a level or a gradient do not, which is why the
    /// open bracket is part of the match.
    fn reads_derivatives(body: &str) -> bool {
        body.contains("dpdx")
            || body.contains("dpdy")
            || body.contains("fwidth")
            || body.contains("textureSample(")
    }

    /// Every function that needs uniform control flow, whether it reads a
    /// derivative itself or calls something that does.
    fn wants_uniform_flow(functions: &[(String, bool, String)]) -> BTreeSet<String> {
        let mut wants: BTreeSet<String> = functions
            .iter()
            .filter(|(_, _, body)| reads_derivatives(body))
            .map(|(name, _, _)| name.clone())
            .collect();

        loop {
            let before = wants.len();
            for (name, _, body) in functions {
                if wants.contains(name) {
                    continue;
                }
                if wants
                    .iter()
                    .any(|called| body.contains(&format!("{}(", called)))
                {
                    wants.insert(name.clone());
                }
            }
            if wants.len() == before {
                return wants;
            }
        }
    }

    /// **What a fragment entry point may not do after it branches**, per
    /// spec 0129.
    ///
    /// A derivative has to be reached by every lane of a quad together, so
    /// WGSL allows one only from uniform control flow. An entry point that
    /// branches on a value the vertex stage interpolated and then reads a
    /// derivative is invalid, and a browser refuses the whole module rather
    /// than the one draw: every pipeline built from it is dead. The air's
    /// branch went in on 2026-12-01, the first browser rebuild after it went
    /// out the next day, and every example on the site drew a black rectangle
    /// until Jake looked at one.
    ///
    /// **Nothing else in the toolchain catches it.** naga parses the exact
    /// shape Dawn refuses and calls it valid, measured 2026-12-03 against
    /// naga 30.0.1 with every validation flag and capability on. So the
    /// native build and the whole test suite pass on a shader no browser will
    /// take, and this is the only thing standing between that and the site.
    /// Tint is what refuses it and Tint is not a Rust crate.
    ///
    /// **The rule is stricter than the specification.** Nothing that wants a
    /// derivative may come after any `if` at all, where WGSL would allow an
    /// `if` on a uniform value. Telling the two apart is the analysis naga
    /// already declined to do, and the shader has no such branch: every
    /// entry point does its derivative work in its opening statements. If a
    /// uniform branch is ever wanted before one, this is the comment to
    /// argue with.
    fn flow_faults(shader: &str) -> Vec<String> {
        let code = code_only(shader);
        let functions = functions(&code);
        let wants = wants_uniform_flow(&functions);
        let mut faults = Vec::new();

        for (name, entry, body) in &functions {
            if !entry {
                continue;
            }
            let branch = match body.find("if ") {
                Some(branch) => branch,
                None => continue,
            };
            let after = &body[branch..];

            if reads_derivatives(after) {
                faults.push(format!("{} reads a derivative after it branches", name));
            }
            for called in &wants {
                if after.contains(&format!("{}(", called)) {
                    faults.push(format!(
                        "{} calls {} after it branches, and {} wants uniform control flow",
                        name, called, called
                    ));
                }
            }
        }

        faults
    }

    #[test]
    fn no_fragment_entry_point_reads_a_derivative_after_it_branches() {
        assert_eq!(flow_faults(MESH), Vec::<String>::new());
        assert_eq!(flow_faults(SHADOW), Vec::<String>::new());
        assert_eq!(flow_faults(TRACE), Vec::<String>::new());
    }

    /// The control, which is the fault as it actually shipped: a branch on an
    /// interpolated value above the thing that samples.
    #[test]
    fn the_rule_catches_the_shape_that_shipped() {
        let broken = "
@group(0) @binding(0) var t: texture_2d<f32>;
fn shaded(in: V) -> vec4<f32> {
    return textureSample(t, s, in.uv);
}
@fragment
fn fs_main(in: V) -> @location(0) vec4<f32> {
    if in.air > 0.0 {
        return vec4<f32>(1.0);
    }
    return shaded(in);
}
";
        assert_eq!(
            flow_faults(broken),
            vec!["fs_main calls shaded after it branches, and shaded wants \
                 uniform control flow"
                .to_string()]
        );
    }
}
