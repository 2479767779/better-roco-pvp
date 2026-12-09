# Setup local PP-OCRv4 ONNX models + ppocr_keys.txt for Better Roco PVP
# Usage (from repo root, requires Python with rapidocr-onnxruntime + onnxruntime):
#   powershell -ExecutionPolicy Bypass -File scripts/setup_models.ps1

$ErrorActionPreference = "Stop"
$dst = Join-Path $PSScriptRoot "..\data\models"
New-Item -ItemType Directory -Force -Path $dst | Out-Null

$py = Join-Path $PSScriptRoot "..\.venv\Scripts\python.exe"
if (-not (Test-Path $py)) { $py = "python" }

& $py -c @"
import pathlib, shutil, onnxruntime as ort, rapidocr_onnxruntime

pkg_models = pathlib.Path(rapidocr_onnxruntime.__file__).parent / 'models'
dst = pathlib.Path(r'$dst')
for name in ('ch_PP-OCRv4_rec_infer.onnx', 'ch_PP-OCRv4_det_infer.onnx'):
    shutil.copy2(pkg_models / name, dst / name)

ort_dll = pathlib.Path(ort.__file__).parent / 'capi' / 'onnxruntime.dll'
if ort_dll.exists():
    shutil.copy2(ort_dll, dst / 'onnxruntime.dll')

sess = ort.InferenceSession(str(dst / 'ch_PP-OCRv4_rec_infer.onnx'), providers=['CPUExecutionProvider'])
chars = sess.get_modelmeta().custom_metadata_map.get('character', '')
(dst / 'ppocr_keys.txt').write_text(chars, encoding='utf-8')
print('Models ready in', dst)
"@
