# ADR-0012: Skills: one for agents that drive Kilat, and a loader so Kilat's own agent can use app skills

- Status: Proposed
- Date: 2027-01-02
- Deciders: Jian

## Context

Two different readers need instructions. An outer agent (Claude Code, Codex, OpenCode) that shells out to `kilat` needs to
know how to run it safely and read its result. Kilat's own model, once it is driving a screen, needs app know-how that the
hard suite keeps showing it lacks: Calc's Name Box and range syntax, where Save As hides its file-type filter, how an
Impress slide is added. Today the second kind lives in `KILAT_TIPS_FILE` (ADR-less, 2000 characters, always sent).
Always-sent text does not scale to Excel, PowerPoint and Photoshop.

## Decision

Both use the `SKILL.md` format the coding harnesses already share: a folder with `SKILL.md` (frontmatter `name` and
`description`, then the body) and optional `references/`. One format means a skill written for Kilat also loads in Claude Code.

1. **Outer skill**, `skills/kilat/SKILL.md` in this repo: when to use Kilat, `kilat run` and its exit codes, `kilat stop`,
   settings and the key, the rule never to run it on a real desktop without the person at the screen, `kilat dash`, and
   how to read a trace. Installed by copying the folder; no code.
2. **Skills inside Kilat**, loaded in three tiers (progressive disclosure, as in the coding harnesses):
   - the system prompt lists each skill's `name` and one-line `description` (about 30 tokens each);
   - a `skill` action with `{name}` returns the body as the next observation, like `zoom` a free look that costs no step
     and counts against a small cap;
   - `references/` files load only when the body points at them, through the same action with `{name, file}`.
3. **Sources**, later wins on a name clash: built-in skills embedded in the binary, then `~/.config/kilat/skills/`, then
   `KILAT_SKILLS_DIR`. `KILAT_TIPS_FILE` is retired once the built-ins cover the generic tips.
4. **A skill is text for the model, never authority.** It cannot change the gate, risk rating, budgets or allowed actions, and
   the loader refuses a body over a size cap. A user-supplied skill is shown to the model as the person's notes, not as system
   text, so it cannot outrank the safety rules in the system prompt.
5. **Text-first compatible.** Skills are plain text, so they help a non-vision model exactly as much (ADR-0009 item 7). Choosing
   a skill by foreground app waits for the element source (TP7); until then the model chooses from the list.

## Rejected

- Always sending every skill: costs tokens on every step and buries the task.
- A Kilat-specific format: throws away skills people already write and the ones a coding agent can author for us.
- Skills that carry tools or scripts: widens the attack surface of a screen-driving agent; revisit separately.

## Consequences

Measuring skills is cheap: run h1 or x1 with and without a skill under Haiku. Skill content is the user's to write, so the
built-ins stay small and generic to an app, never to one task file.
