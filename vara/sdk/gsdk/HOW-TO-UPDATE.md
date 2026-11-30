## Introduction to gsdk metadata

The crate contains `vara_runtime.scale`, the SCALE metadata used to submit
extrinsics to a Substrate node via RPC. CI compares it byte-for-byte with the
metadata extracted from the dev runtime Wasm built for the Linux x86-64 node.
The node build sets `GSDK_METADATA_OUTPUT` to a temporary file so it never
overwrites the checked-in metadata.

## Updating the generated code

You can do it with the following command:

```bash
./scripts/update-gsdk-metadata.sh
```
or directly
```bash
GENERATE_GSDK_METADATA=1 cargo build -p vara-runtime --features dev
```
