# P0

- `onlyIf` is missing: gradle takes a closure, there is no declarative form yet
- built-in `properties` and `dependencies` reports are missing
- a task whose name starts with `-` can't be selected after `--`: the plan still reads it as an unknown option
- file hashes are reused when length and modified time match; gradle's virtual file system also invalidates through file watching, so an edit that keeps both is missed here
- a timeout kills the whole process tree; gradle interrupts the worker thread of in-process work
- `NO-SOURCE` cleanup removes empty parent directories up to the project directory; gradle only removes directories recorded in the output snapshot
- a failed execution keeps the previous history record; gradle stores the state of the failed execution
- after a normal exit, a grandchild that still holds the output pipe keeps the task running until it exits

# P1

- the output pump zero-fills its 8 KiB buffer before every read, and drops the pooled buffer at end of stream instead of recycling it
- `Rows::grouped` sorts its pairs; a counting placement would be O(n)
- `waits::acyclic` recomputes every rank after an out-of-order ordinal edge, O(W·(V+E)) in the worst case; Pearce–Kelly would only move the affected ranks
- one `PathBuf` clone when deleting a stale output fails: the error owns its path, the path is borrowed from history
- the file hash cache checks every entry on save to prune deleted files
