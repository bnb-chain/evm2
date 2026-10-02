# evm2

Fast, customizable EVM implementation in Rust.

## Highlights

- up to **2x faster than revm** from a tighter interpreter, static dispatch tables, and cheaper instruction plumbing.
- **Built for custom EVMs**: extend specs, opcodes, gas schedules, transactions, precompiles, environment data, and inspectors without reshaping the core.
- **Clean extension boundaries**: typed configuration keeps fork logic, transaction handling, host state, and opcode definitions separate while compiling down to a small execution path.

## Example

```rust,ignore
enum CustomSpecId {
    Custom,
    // ...
}

struct CustomTypes;

impl EvmTypes for CustomTypes {
    // ...
}

#[instruction(EvmTypes = CustomTypes)]
fn l1_blocknumber(cx: _) -> out {
    *out = Word::from(cx.state.host().block_env().ext.l1_block_number);
}

fn main() -> Result<()> {
    let spec_id = CustomSpecId::Custom;
    let mut evm = Evm::<CustomTypes>::new(spec_id, ..);
    let tx = CustomTx { .. };
    let executed = evm.transact(&tx)?;
    let result = executed.commit();
    // ...
    Ok(())
}
```

See [`crates/evm2/examples/custom_evm`](crates/evm2/examples/custom_evm) for the complete version.

## Transaction state streams

`ExecutedTx` streams account and storage reads as well as writes through
`StateChangeSink`. `AccountChangeRef::touched` records transaction-level touch,
including unchanged accounts, until the transaction is committed or discarded.
Reverted touches do not survive their checkpoint.

`BlockStateAccumulator` remains content-only: touch-only events do not create
block deltas, and its account events have `touched: false`.

`PendingState::insert_account_with_flags` takes owned original/current account
values and their touched, created and self-destructed metadata. Embeddings that
assemble detached results must preserve those flags for prestate diff traces.

`ExecutionConfig::with_empty_account_clearing(false)` retains touched empty
accounts and their storage changes when the embedding's state consumer owns
EIP-161 clearing. The default still clears them during finalization.
Execution-time EIP-161 rules, self-destruct finalization, and pre-EIP-161 account
materialization are unchanged.

`ethereum::eip7702::validate_one_auth` borrows the unsigned authorization and
takes a lazy authority-recovery callback. Embeddings can reuse native
authorization validation with signed or cached-recovered records without
copying the authorization list or repeating recovery.

## Embedding trace results

`JsInspector::json_result_with_halt_error` accepts the parent domain's finalized
halt description. It changes only the JavaScript result context's halt error;
successful/reverted execution and JavaScript engine errors retain their normal
behavior.

The inspector dependencies pin Boa 0.21.1 and Alloy trace types 2.0.4 to retain
NewL1's JavaScript error formatting and JSON schema, including omitted absent
flat-call transaction hash/index fields. This embedding branch excludes
Amsterdam-only state-gas trace fields and the `stateGasTracer` builtin.
Interpreter state-gas accounting is unchanged.

JavaScript step callbacks run before their opcode executes. `getCost` reports
gas consumed since the previous callback, including transitions between frames,
matching the legacy inspector rather than the current opcode's eventual cost.
Geth structured logs include forwarded child gas in CALL/CREATE `gasCost`;
parity VM traces retain their post-merge gas model. REVERT steps omit the
structured-log error field; halts retain their error descriptions.

Calls to empty bytecode complete without entering the interpreter or recording
a synthetic STOP. Explicit `0x00` bytecode remains an observed opcode, and
empty CREATE initialization retains its existing frame behavior.
Value transfers, precompile dispatch, and call/call-end inspector hooks still
run on the empty-code path.

## Feature flags

All features of the `evm2` crate are listed below. Use `default-features = false` to disable the default set.

| Feature | Default | Description |
| --- | --- | --- |
| `default` | Yes | Enables the features marked below. |
| `std` | Yes | Enables Rust standard library support. |
| `async` | No | Enables asynchronous host I/O through stackful coroutines; requires `std`. |
| `serde` | No | Enables serialization and deserialization with Serde. |
| `arbitrary` | No | Enables arbitrary test data generation in Alloy dependencies. |
| `account-ext` | No | Enables chain-specific account data. |
| `map-hashbrown` | No | Uses hashbrown for Alloy maps and sets. |
| `map-foldhash` | Yes | Uses foldhash as the default hasher for Alloy maps and sets. |
| `asm-keccak` | Yes | Uses the assembly Keccak implementation. |
| `sha3-keccak` | No | Enables the RustCrypto SHA-3 Keccak implementation. |
| `secp256k1` | Yes | Uses libsecp256k1 for the ECRECOVER precompile. |
| `gmp` | Yes | Uses GMP for the modular exponentiation precompile. |
| `bn` | No | Uses substrate-bn for BN254 precompiles when `bn254-mcl` is disabled. |
| `c-kzg` | No | Uses c-kzg for KZG point evaluation. |
| `blst` | Yes | Uses blst for BLS12-381 precompiles and KZG verification when `c-kzg` is disabled. |
| `bn254-mcl` | Yes | Uses MCL for BN254 precompiles; requires `std`. |
| `portable` | Yes | Enables portable builds of the enabled blst and c-kzg backends. |
| `p256-aws-lc-rs` | Yes | Uses AWS-LC for the P256VERIFY precompile. |
| `parse` | Yes | Enables parsing opcode names into `OpCode` values. |
| `nightly` | No | Enables nightly Rust optimizations. |
| `no-tco` | No | Disables automatic selection of the tail-call interpreter backend. |

## Supported Rust Versions (MSRV)

evm2 always aims to stay up-to-date with the latest stable Rust release.

The Minimum Supported Rust Version (MSRV) may be updated at any time, so we can take advantage of new features and improvements in Rust.

#### License

<sup>
Licensed under either of <a href="LICENSE-APACHE">Apache License, Version
2.0</a> or <a href="LICENSE-MIT">MIT license</a> at your option.
</sup>

<br>

<sub>
Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in these crates by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
</sub>
