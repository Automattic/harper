---
name: principles-for-simple-code
description: Used to refine code so it can be easier to review and maintain in the future. Should ALWAYS be used as a second pass after writing code, but can be used for other things too.
---

When modifications are made to a codebase, it is assumed that someone will review and revise that code before it is merged.
Good code optimizes for:

- Reducing the number of total hunks in the diff. The more hunks in a diff, the greater the odds an individual hunk can affect any other one. As such, diff complexity grows quadratically as hunks are added. Make sure there are as few hunks as possible while maintaining code simplicity and readability.
- Idiomaticity. Good code is idiomatic and reuses patterns or phrases found in other parts of the codebase. It can be useful to look around at neighboring modules to see if here is a pattern that can be replicated or mimiced.
