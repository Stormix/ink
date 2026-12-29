# Review a saved design in Git

Run these commands from a terminal with `ink-cli` on your path.

```sh
ink-cli inspect Poster.ink --json
ink-cli textconv Poster.ink
```

`inspect` prints the document ID, name, file version, saved revision and pages in order. The `counts` object gives the number of pages, slides, roots, nodes, assets and font faces.

Both commands read the last save, even when the file is read-only or open in Ink with unsaved edits. They never open a session, take a writer lock, run scripts or read recovery copies. A missing, invalid or unsupported file, a file larger than 256 MiB or a change during the read produces an error on stderr, a nonzero exit code and no design output. If Ink saves a replacement while the command runs, you get one complete revision.

## Set up Git for one checkout

Add this line to `.git/info/attributes` for your own checkout. To share the rule with the team, put it in the repository's `.gitattributes` instead.

```gitattributes
*.ink diff=ink
```

Each person who wants readable diffs runs the following command once in their repository. Then edit and save a tracked design and run `git diff`.

```sh
git config --local diff.ink.textconv "ink-cli textconv"
git diff -- Poster.ink
```

For example, changing a title on a text layer changes one record.

```diff
-["node","title",{"kind":"text","text":"Summer"}]
+["node","title",{"kind":"text","text":"Autumn"}]
```

Each line is a JSON array with a record type, a stable key and a value. Separate records show page, slide, root and child order. Layers include overrides, variable bindings and grid units. Assets show their MIME type and the SHA-256 digest of their bytes. Scripts, shader sources, prototype data and layer animations also use digests.

Git keeps the original `.ink` file. The diff omits revision counters, comments, session details and local file locations. Anyone with the file can still read its contents, including comments. Check visible text and names before sharing a diff.

Use `git diff --no-textconv -- Poster.ink` to see the stored file or make a patch. To turn conversion off, run `git config --local --unset diff.ink.textconv` and remove your local attributes rule.
