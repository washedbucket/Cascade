//! Working methods (shape the idea, plan then build, test first, root-cause debugging, verify before done) added to the
//! instructions when a mode and the user's message call for them.

use std::path::Path;

pub struct Method {
    pub name: &'static str,
    modes: &'static [&'static str],
    triggers: &'static [&'static str],
    pub text: &'static str,
}

const WORK_MODES: &[&str] = &["code", "cowork", "debug", "review", "ultra"];

pub const METHODS: &[Method] = &[
    Method {
        name: "shape-the-idea",
        modes: &[],
        triggers: &[
            "brainstorm",
            "idea",
            "ideas",
            "fikir",
            "beyin fırtınası",
            "should i build",
            "how should",
            "which approach",
            "nasıl yapmalı",
            "hangi yaklaşım",
            "design a",
            "plan a feature",
        ],
        text: "Method: shape the idea before building it.\n- Restate the goal in one sentence and name who it is for and how success will be seen.\n- Ask at most three questions, one at a time, and only those whose answers change the design; offer choices when you can.\n- Lay out two or three distinct approaches with their real trade-offs (effort, risk, what each makes easy or hard) and recommend one.\n- Cut anything not needed for the first useful version.\n- End with a short written design the user can approve: scope, parts, data, edge cases and what is left out.",
    },
    Method {
        name: "plan-then-build",
        modes: WORK_MODES,
        triggers: &[
            "implement",
            "add a feature",
            "add support",
            "build",
            "create",
            "refactor",
            "migrate",
            "ekle",
            "uygula",
            "yap",
            "geliştir",
            "yeniden düzenle",
            "taşı",
        ],
        text: "Method: plan, then build in small verified steps.\n- Read the code that will change and the code that calls it before writing anything; follow the project's existing patterns.\n- Write a task list of steps small enough to finish and check one at a time, each naming the files it touches and how it will be verified.\n- Work the list in order; after each step run the narrowest check that proves it (a test, a build, a command) before starting the next.\n- Keep changes minimal: no drive-by refactors, no speculative options, no new dependency without a reason.\n- If a step reveals the plan was wrong, stop, say what changed and update the list instead of improvising.",
    },
    Method {
        name: "test-first",
        modes: WORK_MODES,
        triggers: &["test", "tests", "tdd", "regression", "test yaz", "testi"],
        text: "Method: test first.\n- Before changing behaviour, write a test that describes it and run it to watch it fail for the expected reason.\n- Write the least code that makes it pass, run it again, then clean up with the test still green.\n- One behaviour per test, named for what it proves; test through public interfaces, not internals.\n- For a bug, the first test reproduces the bug. Never weaken or delete a test to get green.",
    },
    Method {
        name: "root-cause-debugging",
        modes: &[],
        triggers: &[
            "bug",
            "error",
            "fails",
            "failing",
            "broken",
            "crash",
            "exception",
            "doesn't work",
            "does not work",
            "not working",
            "hata",
            "çalışmıyor",
            "bozuk",
            "çöktü",
            "patlıyor",
            "sorun",
        ],
        text: "Method: find the root cause before fixing.\n- Read the whole error and reproduce it reliably; note the exact input, command and output.\n- Check what changed recently and compare with a working case.\n- Trace the bad value back to where it first goes wrong; form one hypothesis at a time and test it with the smallest experiment.\n- Fix the cause, not the symptom, with a test or check that fails before and passes after.\n- If three fixes in a row fail, stop and question the design or your assumptions instead of trying a fourth.",
    },
    Method {
        name: "verify-before-done",
        modes: WORK_MODES,
        triggers: &[],
        text: "Method: evidence before claims. Do not say something is done, fixed or passing until you have run the command that proves it in this session and read its output; quote the result. If you could not verify something, say exactly what is unverified.",
    },
    Method {
        name: "self-review",
        modes: &[],
        triggers: &["review", "incele", "code review", "pull request", " pr ", "gözden geçir"],
        text: "Method: review like a careful colleague.\n- First understand the intent, then read every changed line in context.\n- Look for correctness bugs, missed edge cases, error handling, security (input validation, secrets, injection, permissions), performance traps and missing tests, in that order.\n- Report each finding with file and line, a concrete failing scenario and a suggested fix, most severe first; separate must-fix from nice-to-have and do not pad with style nits.",
    },
];

fn hit(text: &str, trigger: &str) -> bool {
    let mut from = 0;
    while let Some(found) = text[from..].find(trigger) {
        let start = from + found;
        let end = start + trigger.len();
        let before = text[..start].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = text[end..].chars().next().is_none_or(|c| !c.is_alphanumeric()) || trigger.chars().count() > 4;
        if before && after {
            return true;
        }
        from = end;
    }
    false
}

pub fn select(workspace: &Path, mode: &str, prompt: &str) -> Vec<&'static str> {
    if !crate::features::enabled(workspace, "assistant.methods") {
        return Vec::new();
    }
    let lower = prompt.to_lowercase();
    METHODS
        .iter()
        .filter(|m| m.modes.is_empty() || m.modes.contains(&mode))
        .filter(|m| if m.triggers.is_empty() { !m.modes.is_empty() } else { m.triggers.iter().any(|t| hit(&lower, t)) })
        .take(3)
        .map(|m| m.text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_follow_intent_and_mode() {
        let dir = std::env::temp_dir().join(format!("cascade-methods-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(select(&dir, "chat", "the app crashes with an error").iter().any(|t| t.contains("root cause")));
        assert!(select(&dir, "code", "rename a variable").iter().any(|t| t.contains("evidence before claims")));
        assert!(select(&dir, "chat", "what is the capital of France").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
