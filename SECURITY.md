# Security Policy

## Reporting a vulnerability

Please do **not** open a public issue. Report vulnerabilities privately via
[GitHub private vulnerability reporting](https://github.com/SXongin/crabui/security/advisories/new).

Include:

- a description of the vulnerability and its impact;
- steps to reproduce, ideally a minimal OpenUI Lang program or JSON input;
- affected crate versions, if you know them.

Reports are acknowledged within a few business days, and we coordinate the fix
and disclosure together with you.

## Scope

In scope: the CrabUI crates in this repository (`crabui`,
`crabui-channel-feishu`, `crabui-a2ui`, `crabui-cli`) and the repository's docs
and workflow configuration.

Out of scope: downstream host applications (model calls, Feishu API transport,
token handling, storage, delivery), and the upstream OpenUI project or the
Feishu platform itself — report those to their respective maintainers.
