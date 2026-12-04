# Security

## Reporting a vulnerability

Please report a security problem privately, through GitHub's private vulnerability reporting on this repository: open
the **Security** tab and choose **Report a vulnerability**. Do not open a public issue for it.

You get a first answer within 14 days.

## What each release is checked for

Before each release, the dependencies of the programs in this repository are checked against public advisory databases:

- the Rust crates of the server, the desktop client, the Android app, the relay and the chat, against the RustSec
  advisory database;
- the C libraries that are built into those programs, and the Java and Kotlin libraries of the Android app, against
  OSV (where OSV knows them: of the Java and Kotlin libraries of the app it knows few).

Every advisory that is found gets a written judgement before the release goes out: it is repaired, or the reason it
can wait is written down (for example, the affected code is not used by the programs).

Vulnerabilities in the Rust crates (RustSec advisories) that a release fixes are listed under **Security** in its
section of [CHANGELOG.md](CHANGELOG.md).

## Scope

In scope: the code in this repository and the files attached to its releases.

Not in scope:

- the computers and phones the programs run on, their operating system and its updates;
- Thetis, including the ThetisLink fork of it: a separate project, not covered by these checks;
- a relay you host yourself: keeping its server and its Docker images up to date is yours. The relay in this
  repository is the source and the Docker files to build it from.
