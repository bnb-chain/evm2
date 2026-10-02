//! Consumer-visible JS callback order, gas costs, and frame-local state.

use super::*;
use alloy_consensus::TxLegacy;
use alloy_primitives::hex;
use evm2::{
    BaseEvmTypes, Precompiles, SpecId,
    bytecode::Bytecode,
    ethereum::{TxEnvelope, ethereum_tx_registry},
    evm::{AccountInfo, CacheDB, EmptyDB},
    interpreter::Host,
};
use serde_json::{Value, json};

fn make_evm(
    code: Bytes,
    child: Option<Bytes>,
) -> (Evm<'static, BaseEvmTypes>, Recovered<TxEnvelope>) {
    let address = Address::repeat_byte(0x11);
    let mut db = CacheDB::new(EmptyDB::default());
    db.insert_account_info(
        &address,
        AccountInfo { code: Some(Bytecode::new_legacy(code)), ..Default::default() },
    );
    if let Some(child) = child {
        db.insert_account_info(
            &Address::repeat_byte(0x22),
            AccountInfo { code: Some(Bytecode::new_legacy(child)), ..Default::default() },
        );
    }
    let evm = Evm::<BaseEvmTypes>::new(
        SpecId::CANCUN,
        evm2::env::BlockEnvExt::default(),
        ethereum_tx_registry(SpecId::CANCUN),
        db,
        Precompiles::base(SpecId::CANCUN),
    );
    let tx = Recovered::new_unchecked(
        TxEnvelope::Legacy(TxLegacy {
            gas_limit: 1_000_000,
            to: TxKind::Call(address),
            ..Default::default()
        }),
        Address::ZERO,
    );
    (evm, tx)
}

/// Runs the tracer script against the given code and returns its `result()` value.
fn trace(script: &str, code: Bytes, child: Option<Bytes>) -> Value {
    let (mut evm, tx) = make_evm(code, child);
    evm.set_inspector(JsInspector::new(script.to_string(), Value::Null).unwrap());
    let res = evm.transact(&tx).unwrap().detach();
    let mut inspector = evm.clear_inspector_as::<JsInspector>().unwrap();
    let block = *evm.block_env();
    inspector.json_result(&res, &tx, &block, evm.database_mut()).unwrap()
}

#[test]
fn call_step_keeps_parent_memory_before_child_output_is_copied() {
    let script = r#"{
        calls: [], children: [],
        step: function(log) {
            var op = log.op.toString();
            if (log.getDepth() === 0 && ['CALL', 'CALLCODE', 'DELEGATECALL', 'STATICCALL'].indexOf(op) !== -1) {
                this.calls.push([log.stack.peek(0).toString(), toHex(log.memory.slice(0, 32))]);
            }
            if (log.getDepth() === 1 && (op === 'RETURN' || op === 'REVERT')) {
                this.children.push(toHex(log.memory.slice(0, 32)));
            }
        },
        fault: function() {},
        result: function() { return { calls: this.calls, children: this.children }; }
    }"#;
    let parent_word = format!("0x{:064x}", 0xff);
    let child_word = format!("0x{:064x}", 0xaa);
    for opcode in [op::CALL, op::CALLCODE, op::DELEGATECALL, op::STATICCALL] {
        for terminal in [op::RETURN, op::REVERT] {
            let mut parent = hex!("60ff600052").to_vec();
            for _ in 0..2 {
                parent.extend_from_slice(&hex!("6020600060006000"));
                if matches!(opcode, op::CALL | op::CALLCODE) {
                    parent.extend_from_slice(&hex!("6000"));
                }
                parent.push(op::PUSH20);
                parent.extend_from_slice(Address::repeat_byte(0x22).as_slice());
                parent.extend_from_slice(&[op::PUSH2, 0xff, 0xff, opcode, op::POP]);
            }
            parent.push(op::STOP);
            let mut child = hex!("60aa60005260206000").to_vec();
            child.push(terminal);
            let view = trace(script, parent.into(), Some(child.into()));
            assert_eq!(view["calls"], json!([["65535", parent_word], ["65535", child_word]]));
            assert_eq!(view["children"], json!([child_word, child_word]));
        }
    }
}

#[test]
fn create_step_keeps_parent_operands_and_memory_outside_initcode() {
    let script = r#"{
        creation: [], after: [], children: [],
        step: function(log) {
            var op = log.op.toString();
            if (log.getDepth() === 0 && (op === 'CREATE' || op === 'CREATE2')) {
                var operands = [];
                for (var i = 0; i < log.stack.length(); i++) operands.push(log.stack.peek(i).toString());
                this.creation.push([operands, toHex(log.memory.slice(0, 32))]);
            }
            if (log.getDepth() === 0 && op === 'POP') this.after.push(toHex(log.memory.slice(0, 32)));
            if (log.getDepth() === 1 && op === 'RETURN') this.children.push(toHex(log.memory.slice(0, 32)));
        },
        fault: function() {},
        result: function() { return { creation: this.creation, after: this.after, children: this.children }; }
    }"#;
    let parent_memory = format!("0x{}60aa60005260006000f3", "00".repeat(22));
    let child_memory = format!("0x{:064x}", 0xaa);
    for opcode in [op::CREATE, op::CREATE2] {
        let mut code = hex!("6960aa60005260006000f3600052").to_vec();
        if opcode == op::CREATE2 {
            code.extend_from_slice(&hex!("6001"));
        }
        code.extend_from_slice(&hex!("600a60166000"));
        code.extend_from_slice(&[opcode, op::POP, op::STOP]);
        let view = trace(script, code.into(), None);
        let operands = if opcode == op::CREATE2 {
            json!(["0", "22", "10", "1"])
        } else {
            json!(["0", "22", "10"])
        };
        assert_eq!(view["creation"], json!([[operands, parent_memory]]));
        assert_eq!(view["after"], json!([parent_memory]));
        assert_eq!(view["children"], json!([child_memory]));
    }
}

#[test]
fn parent_call_step_precedes_child_steps() {
    // A parent CALL's step callback must run before the child frame executes, so the
    // CALL@pc:depth entry precedes every child entry, as in the legacy inspector.
    let script = r#"{
        ops: [],
        step: function(log) { this.ops.push(log.op.toString() + '@' + log.getPC() + ':' + log.getDepth()); },
        fault: function() {},
        result: function() { return this.ops; }
    }"#;
    let mut parent = hex!("60006000600060006000").to_vec();
    parent.push(op::PUSH20);
    parent.extend_from_slice(Address::repeat_byte(0x22).as_slice());
    parent.extend_from_slice(&hex!("61fffff100"));
    let child = hex!("6000545000"); // PUSH1 0, SLOAD, POP, STOP
    let ops = trace(script, parent.into(), Some(child.into()));
    let ops = ops.as_array().unwrap();
    let call = ops
        .iter()
        .position(|op| op.as_str().unwrap().starts_with("CALL@"))
        .expect("CALL step recorded");
    let child = ops
        .iter()
        .position(|op| op.as_str().unwrap().ends_with(":1"))
        .expect("child step recorded");
    assert!(call < child, "parent CALL step must precede child steps: {ops:?}");
}

#[test]
fn get_cost_reports_gas_consumed_since_previous_step() {
    // `getCost` reports the gas consumed since the previous step callback, not the cost of
    // the opcode about to execute: the first step reports 0, the SLOAD step reports the
    // preceding PUSH1's 3, and the SLOAD's own cold 2100 surfaces on the STOP step.
    let script = r#"{
        costs: [],
        step: function(log) { this.costs.push(log.getCost()); },
        fault: function() {},
        result: function() { return this.costs; }
    }"#;
    let costs = trace(script, hex!("60005400").into(), None); // PUSH1 0, SLOAD, STOP
    assert_eq!(costs, json!([0, 3, 2100]));
}
