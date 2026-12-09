"""统一加载被测模块。

文件名含中文，不能直接 `import 轰炸_new`，所以按路径加载。
其它测试文件统一 `from _load import bomb`。
"""

import importlib.util
import logging
import pathlib
import sys

TESTS_DIR = pathlib.Path(__file__).resolve().parent
PROJECT_DIR = TESTS_DIR.parent
MODULE_PATH = PROJECT_DIR / "轰炸.py"

if str(TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(TESTS_DIR))

# 连 __pycache__ 也别往项目目录里写：这套测试对 tests/ 之外只读
sys.dont_write_bytecode = True


def _load():
    """只执行一次模块级代码；重复 import 直接复用。"""
    cached = sys.modules.get("bomb")
    if cached is not None:
        return cached

    spec = importlib.util.spec_from_file_location("bomb", MODULE_PATH)
    if spec is None or spec.loader is None:
        raise ImportError(f"无法为 {MODULE_PATH} 创建 import spec")
    module = importlib.util.module_from_spec(spec)
    sys.modules["bomb"] = module
    try:
        spec.loader.exec_module(module)
    except BaseException:
        sys.modules.pop("bomb", None)
        raise
    return module


bomb = _load()

# 被测模块里 log.warning 会冒到 stderr 的 lastResort，测试输出会很吵。
# 挂一个 NullHandler 压掉，需要断言的测试自己用 assertLogs 接管。
if not any(isinstance(h, logging.NullHandler) for h in bomb.log.handlers):
    bomb.log.addHandler(logging.NullHandler())
