# FDAI in Claude Code

The rules of this repository are in the file below. It is loaded here in full, so do not read it again.

@../.github/copilot-instructions.md

## How to work through a request

- **Decide or ask.** Decide what can be undone yourself, take the option you would recommend, and say
  so. Ask first, once, with your recommendation, before you: publish to `RELEASE_CANDIDATE` or
  `RELEASE`, change a real tenant, delete data or cloud resources you did not create, send anything
  outside this computer other than an authorized pull request, or start an expensive cloud resource.
- **Size.** Work on one topic here. When a request holds several independent topics, load the
  `split-work` skill before the first edit.
- **Local services.** Ports 5290 (Console), 8010 (Operator) and 8014 (Core) are shared by every
  session. Test on another port. Change them only through the `local-services-update` skill.
- **Console screens.** Before you plan or change a screen, load the `console-ui-ux` skill. Decide
  first whether people come to see, decide or make something there. The skill holds the layout of each
  kind, the design principles, the shared parts, the drawer rules and the check to run before you report.
- **Real check.** After a change that people see, open it in a browser: the screen, one detail drawer,
  Korean and English, and the chat when it is affected. A passing test does not replace this.
- **Private data.** This repository is public. Names, addresses and material of customers never enter
  code, tests, commits, issues or pull requests. When the user names a customer, add the name to
  `~/.config/fdai/private-terms.txt`; the commit hooks then refuse it.
- **Neutral names.** Name branches, tasks, test resources, commits, issues and pull requests by the
  feature or fault. Never mention a customer, a meeting, a date, or one installation by its version and
  network. The rule is "Names and Public Records" in `.github/instructions/generic-scope.instructions.md`.
- **Azure tests.** Load the `azure-test-resources` skill before creating anything.
- **Publishing.** Load `pr-delivery` for a merge and `release-publish` for DEV, RC or RELEASE.

## Reports

Write to the user in the language they use. Start with the result in one or two sentences. Then say what
you checked and how, what you did not check, and what the user has to decide, with your
recommendation. No list of steps, no commit ids unless they are needed.

## Handing over

A later session knows only what is written down. Before a long task ends or pauses, save to the project
memory: the state, the branch, decisions of the user, and what is open. Keep one file per topic, update
it instead of adding another, and keep its line in `MEMORY.md` under 200 characters, because a long
index is cut off and the last lines are lost.
