"""Pure-Python ONNX Opset 17 protobuf writer & JSON checkpoint saver for PolicyValueNet."""

from __future__ import annotations

import json
import struct
from pathlib import Path
import numpy as np


def _varint(val: int) -> bytes:
    out = bytearray()
    v = int(val)
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            break
    return bytes(out)


def _tag(field: int, wire_type: int) -> bytes:
    return _varint((field << 3) | wire_type)


def _bytes_field(field: int, data: bytes) -> bytes:
    return _tag(field, 2) + _varint(len(data)) + data


def _str_field(field: int, s: str) -> bytes:
    return _bytes_field(field, s.encode("utf-8"))


def _int_field(field: int, v: int) -> bytes:
    return _tag(field, 0) + _varint(v)


def _tensor_proto(name: str, arr: np.ndarray) -> bytes:
    a = np.ascontiguousarray(arr, dtype="<f4")
    buf = bytearray()
    for d in a.shape:
        buf.extend(_int_field(1, int(d)))
    buf.extend(_int_field(2, 1))  # TensorProto.DataType.FLOAT = 1
    buf.extend(_str_field(8, name))
    buf.extend(_bytes_field(9, a.tobytes()))
    return bytes(buf)


def _value_info_proto(name: str, dims: list[int | str]) -> bytes:
    shape_buf = bytearray()
    for d in dims:
        if isinstance(d, str):
            dim_msg = _str_field(2, d)
        else:
            dim_msg = _int_field(1, int(d))
        shape_buf.extend(_bytes_field(1, dim_msg))

    tensor_type = _int_field(1, 1) + _bytes_field(2, bytes(shape_buf))
    type_proto = _bytes_field(1, tensor_type)
    return _str_field(1, name) + _bytes_field(2, type_proto)


def _attr_int(name: str, value: int) -> bytes:
    return _str_field(1, name) + _int_field(3, value) + _int_field(20, 2)


def _node_proto(
    op_type: str,
    inputs: list[str],
    outputs: list[str],
    name: str,
    attrs: list[bytes] | None = None,
) -> bytes:
    buf = bytearray()
    for inp in inputs:
        buf.extend(_str_field(1, inp))
    for out in outputs:
        buf.extend(_str_field(2, out))
    buf.extend(_str_field(3, name))
    buf.extend(_str_field(4, op_type))
    if attrs:
        for a in attrs:
            buf.extend(_bytes_field(5, a))
    return bytes(buf)


def export_mlp_onnx(weights: dict[str, np.ndarray], out_path: str | Path) -> Path:
    """Export 98 -> H1 -> H2 -> (policy_logits[13], value[1]) to ONNX Opset 17."""
    obs_dim = int(weights["w1"].shape[1])
    num_actions = int(weights["wp"].shape[0])

    initializers = [
        _tensor_proto("w1", weights["w1"]),
        _tensor_proto("b1", weights["b1"]),
        _tensor_proto("w2", weights["w2"]),
        _tensor_proto("b2", weights["b2"]),
        _tensor_proto("wp", weights["wp"]),
        _tensor_proto("bp", weights["bp"]),
        _tensor_proto("wv", weights["wv"]),
        _tensor_proto("bv", weights["bv"]),
    ]

    nodes = [
        _node_proto("Gemm", ["obs", "w1", "b1"], ["z1"], "gemm1", [_attr_int("transB", 1)]),
        _node_proto("Relu", ["z1"], ["h1"], "relu1"),
        _node_proto("Gemm", ["h1", "w2", "b2"], ["z2"], "gemm2", [_attr_int("transB", 1)]),
        _node_proto("Relu", ["z2"], ["h2"], "relu2"),
        _node_proto(
            "Gemm", ["h2", "wp", "bp"], ["policy_logits"], "gemm_policy", [_attr_int("transB", 1)]
        ),
        _node_proto("Gemm", ["h2", "wv", "bv"], ["v_raw"], "gemm_value", [_attr_int("transB", 1)]),
        _node_proto("Tanh", ["v_raw"], ["value"], "tanh_value"),
    ]

    graph_buf = bytearray()
    for n in nodes:
        graph_buf.extend(_bytes_field(1, n))
    graph_buf.extend(_str_field(2, "roco_pvp_policy_value"))
    for init in initializers:
        graph_buf.extend(_bytes_field(5, init))
    graph_buf.extend(_bytes_field(11, _value_info_proto("obs", ["batch", obs_dim])))
    graph_buf.extend(_bytes_field(12, _value_info_proto("policy_logits", ["batch", num_actions])))
    graph_buf.extend(_bytes_field(12, _value_info_proto("value", ["batch", 1])))

    opset_import = _str_field(1, "") + _int_field(2, 17)

    model_buf = bytearray()
    model_buf.extend(_int_field(1, 8))  # ir_version = 8
    model_buf.extend(_str_field(2, "better-roco-pvp-rl"))
    model_buf.extend(_str_field(3, "0.1"))
    model_buf.extend(_str_field(4, "roco.pvp"))
    model_buf.extend(_int_field(5, 1))
    model_buf.extend(_bytes_field(7, bytes(graph_buf)))
    model_buf.extend(_bytes_field(8, opset_import))

    out = Path(out_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(bytes(model_buf))
    # Touch struct import check so unused warning doesn't arise if inspected
    _ = struct.pack("<f", 1.0)
    return out


def save_json_checkpoint(
    weights: dict[str, np.ndarray],
    out_path: str | Path,
    metadata: dict | None = None,
) -> Path:
    payload = {
        "obs_dim": int(weights["w1"].shape[1]),
        "hidden1": int(weights["w1"].shape[0]),
        "hidden2": int(weights["w2"].shape[0]),
        "num_actions": int(weights["wp"].shape[0]),
        "w1": weights["w1"].astype(np.float32).tolist(),
        "b1": weights["b1"].astype(np.float32).tolist(),
        "w2": weights["w2"].astype(np.float32).tolist(),
        "b2": weights["b2"].astype(np.float32).tolist(),
        "wp": weights["wp"].astype(np.float32).tolist(),
        "bp": weights["bp"].astype(np.float32).tolist(),
        "wv": weights["wv"].astype(np.float32).tolist(),
        "bv": weights["bv"].astype(np.float32).tolist(),
        "metadata": metadata or {},
    }
    out = Path(out_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(payload), encoding="utf-8")
    return out


def load_json_checkpoint(path: str | Path) -> tuple[dict[str, np.ndarray], dict]:
    """Load MLP PolicyValueNet weights and metadata from a JSON checkpoint."""
    raw = json.loads(Path(path).read_text(encoding="utf-8"))
    keys = ("w1", "b1", "w2", "b2", "wp", "bp", "wv", "bv")
    weights = {k: np.array(raw[k], dtype=np.float32) for k in keys}
    return weights, dict(raw.get("metadata") or {})
