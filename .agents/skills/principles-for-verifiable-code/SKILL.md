---
name: principles-for-verifiable-code
description: Used to refine code so it can be better demonstrated to be correct.
---

When code is written or edited, it is imperative that the resulting code is demonstrated to be _correct_ and absent of preventable bugs.
Some principles to verify and demonstrate code correctness:

- Individual modules should be unit-tested rigorously.
    - Do not add tests without consulting the owner of the edit. In a code-writing session, that is the human. In a PR, that is the maintainer of the repository.
    - Unit tests should never be nested and should be labeled in clear English that directly describes what they do.
- UI apps should be opened and viewed directly, both by the direct author of an edit (i.e. an agent) and by the person responsible for maintaining it.
    - In a PR, always take a screenshot or screen recording and include it in the PR description or propose doing so if you cannot edit the PR description yourself.
    - In a code writing session, offer to show a screenshot or screen recording to the human.
    - Ensure that the UI looks the way you imagine it should be reviewing it yourself visually.
- Code should always be subject to the best static checking available.
    - If given feedback about code for some stylistic reason, you may consider proposing a modification to a static checker.
