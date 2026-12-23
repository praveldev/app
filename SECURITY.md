# Security policy

## Supported versions

`pravel-app` is in development and has no stable release. Only the latest state of the `main` branch gets security fixes.

## Report a vulnerability

Please do not open a public issue. Use [private vulnerability reporting](https://github.com/praveldev/app/security/advisories/new) on GitHub, which only the maintainers can read. Include:

- what an attacker can do, and what they need for it
- the smallest program or page that shows it
- the commit, the features you use, the system and the version of Rust

We confirm the report, tell you whether we can reproduce it, and agree with you on when to publish it. You are named in the advisory unless you prefer not to be.

## What counts

Examples: a page from another address that calls a command without a capability, a call that passes a guard it should not pass, a payload or the text of an internal error that reaches the page or a log, and a command that runs before the application is ready or after its shutdown.
