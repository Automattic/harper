---
title: Reviewing Pull Requests
description: Download Harper build artifacts and test proposed changes locally when reviewing pull requests.
---

# Reviewing Pull Requests

There are a lot of individual components and artifacts that make up Harper.
How a patch gets reviewed depends significantly on which component or artifact it affects.
This page seeks to document the tooling available for downloading and testing patches on a local machine.

## Patches to `harper-core`

If a patch only affects a grammar rule, it should only be touching `harper-core`.
This means you can test the change using any Harper frontend (of which there are many).

### Using GitHub Actions Artifacts

We run builds for a variety of platforms whenever a Pull Request is pushed to.
You can use these to review changes to various aspects of Harper, including `harper-ls`, `harper-cli`, and the Visual Studio Code plugin.

![How to download the Windows Visual Studio Code plugin from the GitHub Actions run.](../images/download_artifact.gif)

### Testing Using Cargo and `harper-cli`

Most of our build tooling exists for Harper's various integrations.
If you are testing `harper-core`, you can skip all the fluff and compile the patch using [Cargo](https://doc.rust-lang.org/cargo/) directly.

```bash
cargo install --git https://github.com/automattic/harper --branch <branch-name> <binary-artifact> --locked
```

For example, for [PR #445](https://github.com/Automattic/harper/pull/455), we can install the patched version of the `harper-cli` debug tool with the following command:

```bash
cargo install --git https://github.com/automattic/harper --branch somewhat-something harper-cli --locked
```

From there, you can run the tool on any file with `harper-cli lint <path>`.

