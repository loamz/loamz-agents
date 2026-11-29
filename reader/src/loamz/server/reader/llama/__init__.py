"""Model servers this process runs or reaches: a pool of ``llama-server`` children (one per GPU, or one on CPU) or
pre-existing remote endpoints, dispatched least-loaded. Standard library only; GPU detection reads NVML when the
``nvidia-ml-py`` package is installed, else ``nvidia-smi``, else assumes CPU."""

from loamz.server.reader.llama.hardware import detect
from loamz.server.reader.llama.pool import LocalLlamaServerPool, RemoteInferencePool
from loamz.server.reader.llama.types import InferenceEndpoint, InferencePool, PoolWorker
from loamz.server.reader.llama.vram import VramLedger

__all__ = [
    "InferenceEndpoint",
    "InferencePool",
    "LocalLlamaServerPool",
    "PoolWorker",
    "RemoteInferencePool",
    "VramLedger",
    "detect",
]
