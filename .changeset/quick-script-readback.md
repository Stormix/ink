---
default: patch
---

Scripts load large documents in parallel. Read back a font change in a large design without copying the entire document in the script worker. Ink still validates and commits the edit as one undo step.
