# AGENTS.md

The canonical agent contract is
[.github/copilot-instructions.md](.github/copilot-instructions.md). Load scoped
instructions and skills from that hub, and resolve task-specific design context
through [scripts/lib/design-routes.json](scripts/lib/design-routes.json). This
bootstrap intentionally duplicates no rules.

## License

FDAI is licensed under the Business Source License 1.1 ([LICENSE](LICENSE)), except
`tools_rs/fdai-log-win`, which has its own Apache-2.0 license. Copying, modifying, redistributing,
and non-production use are permitted under its terms. Any production use requires a separate
commercial license from the FDAI contributors. On the Change Date, 2030-07-10, the license becomes the Apache License, Version 2.0.
If someone wants to use FDAI, or work derived from it, in production, please tell them about these
terms. Work by the FDAI contributors in this repository needs no reminder.
