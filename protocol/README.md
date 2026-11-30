# protocol/

The sync contract between the phone app (`android/`, Kotlin) and the PC hub (`desktop/`, Rust).
The spec in prose is [`docs/SYNC.md`](../docs/SYNC.md). Both test suites read the same files
here, so a change to the protocol is a change to these files first.

```
schema/      JSON Schema draft 2020-12, one file per document or message
  common.json        shared $defs (track, ref, profile, tombstone, ...)
  profile-doc.json   one profile's library, the unit that is merged
  profiles.json      GET /api/profiles
  doc-response.json  GET /api/profiles/{id}, POST /api/profiles/{id}/merge
  health.json, error.json
  together.json      Listen Together WebSocket frames, both directions
  connect.json       Hikari Connect WebSocket frames, both directions
  merge-case.json    the shape of a merge fixture
fixtures/
  valid/<schema>.<name>.json     must validate against schema/<schema>.json
  invalid/<schema>.<name>.json   must NOT validate
  merge/<name>.json              {name, note, local, remote, expected}
check.py     validates all of the above and holds the reference merge (python3 + jsonschema)
```

Run `python3 protocol/check.py` after touching anything here. It exits non-zero on a failure.

## What each app's tests must do

For every `fixtures/merge/*.json`:

1. parse `local`, `remote`, `expected` into the app's own types (this also proves the app can
   read every field, so do it with unknown-key errors on)
2. assert `merge(local, remote) == expected`, `merge(remote, local) == expected` and
   `merge(expected, expected) == expected`
3. compare as parsed JSON: object key order does not matter, array order does
   (`history`, playlist `items`)

Also parse every `fixtures/valid/*.json` with the app's decoder, and serialize it back: the result
must be the same JSON value (round trip, nothing dropped). Schema validation itself is only done
by `check.py`.

The Kotlin and Rust merges are line-for-line copies of `merge()` in `check.py`. The one subtle
part is the tie-break `canon()`: compact JSON, keys sorted, non-ASCII not escaped, compared as
UTF-8 **bytes** (Kotlin's `String.compareTo` compares UTF-16 units, which differs above U+FFFF:
compare `encodeToByteArray()` instead).

## Paths

The fixtures are found relative to the build file, never the working directory.

PC (Rust), any crate in `desktop/crates/<crate>/`:

```rust
const PROTOCOL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../protocol");
// e.g. std::fs::read_dir(format!("{PROTOCOL}/fixtures/merge"))
```

Android (Kotlin), Gradle root is `android/`, module e.g. `android/shared/`. In that module's
`build.gradle.kts`:

```kotlin
tasks.withType<Test>().configureEach {
    systemProperty("hm.protocol", rootDir.resolve("../protocol").absolutePath)
}
// in the test: File(System.getProperty("hm.protocol"), "fixtures/merge").listFiles()
```
