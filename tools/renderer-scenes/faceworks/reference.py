"""Build a private headless D3D11 reference with the upstream lighting and geometry."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import numpy as np
from PIL import Image
from shots import conditions

REV = "1624b67e26b984d393f053fbf2761e5c6207b44e"
DXUT = "6c687f76cb984424b169ac937ed7739be012d994"
DXUT_PATH = "samples/externals/DXUT"
SIZE = (1920, 1080)


def git(path, *args):
    return subprocess.check_output(["git", "-C", path, *args]).decode().strip()


def checkout(folder):
    folder.mkdir(parents=True, exist_ok=True)
    src = folder / "FaceWorks"
    if not src.exists():
        subprocess.run(["git", "clone", "--no-checkout", "--filter=blob:none",
                        "https://github.com/NVIDIAGameWorks/FaceWorks.git", src], check=True)
        subprocess.run(["git", "-C", src, "checkout", "--detach", REV], check=True)
        subprocess.run(["git", "-C", src, "submodule", "update", "--init"], check=True)
    for tree, rev in [(src, REV), (src / DXUT_PATH, DXUT)]:
        if git(tree, "rev-parse", "HEAD") != rev or git(tree, "status", "--porcelain", "-uno"):
            raise ValueError(f"Expected clean checkout of {rev} in {tree}")
    return src


def copy_sources(src, dest):
    # Only the build directory is instrumented. Never patch the user's checkout.
    for item in git(src, "ls-files", "-z").rstrip("\0").split("\0"):
        if item == DXUT_PATH:
            copy_sources(src / item, dest / item)
        elif not item.startswith(("samples/media/", "doc/")):
            target = dest / item
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src / item, target)


def instrument(build):
    project = build / "samples/d3d11"
    for source in ["sample_d3d11.cpp", "scenes.cpp"]:
        path = project / source
        body = path.read_bytes().decode("latin1")
        body = body.replace("DXUTGetD3D11Device()", "captureDevice")
        body = body.replace("DXUTGetD3D11DeviceContext()", "captureContext")
        headers = """
#include <d3d11.h>
extern ID3D11Device* captureDevice;
extern ID3D11DeviceContext* captureContext;
"""
        if source == "sample_d3d11.cpp":
            headers += f"""
#include <DirectXMath.h>
ID3D11Device* captureDevice;
ID3D11DeviceContext* captureContext;
ID3D11DepthStencilView* captureDepth;
constexpr unsigned captureWidth = {SIZE[0]}, captureHeight = {SIZE[1]};
DirectX::XMMATRIX captureView, captureProj;
DirectX::XMVECTOR captureEye;
static HRESULT viewport(ID3D11DeviceContext* ctx) {{
    D3D11_VIEWPORT vp = {{0,0,float(captureWidth),float(captureHeight),0,1}};
    ctx->RSSetViewports(1, &vp);
    return S_OK;
}}
"""
            for before, after in [
                ("wWinMain(", "unusedInteractiveMain("),
                ("DXUTGetWindowHeight()", "captureHeight"),
                ("DXUTSetupD3D11Views(", "viewport("),
                ("DXUTGetD3D11DepthStencilView()", "captureDepth"),
                ("DXUTGetD3D11RenderTargetView()", "g_pRtvNonSrgb"),
                ("g_pSceneCur->Camera()->GetViewMatrix()", "captureView"),
                ("g_pSceneCur->Camera()->GetProjMatrix()", "captureProj"),
                ("g_pSceneCur->Camera()->GetEyePt()", "captureEye"),
                ("GetAsyncKeyState(' ')", "0"),
            ]:
                if before not in body:
                    raise ValueError(f"FaceWorks entry missing: {before}")
                body = body.replace(before, after)
            for key in ["sceneTest", "sceneHand", "sceneDragon", "sceneManjaladon",
                        "sceneWarriorHead", "bkgndForest", "bkgndNight", "bkgndTunnel"]:
                body = "\n".join(line for line in body.split("\n")
                                 if f"V_RETURN(g_{key}.Init(" not in line)
            body += "\n" + Path(__file__).with_suffix(".cpp").read_text(encoding="utf8")
        path.write_bytes((headers + body).encode("latin1"))
    # Keep linear, exposed RGB. The common comparison tool applies the
    # sample's display transform after compositing for every renderer.
    tone = project / "shaders/tonemap.hlsli"
    data = tone.read_bytes()
    marker = b"rgb *= g_exposure;"
    if data.count(marker) != 1:
        raise ValueError("unexpected tone map")
    tone.write_bytes(data.replace(marker, marker + b"\n\treturn rgb;"))


def build_reference(src, build):
    copy_sources(src, build)
    instrument(build)
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    exe = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
                                   "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                                   "-find", "MSBuild/Current/Bin/MSBuild.exe"], text=True).strip()
    project = build / "samples/build/vs2015"
    subprocess.run([exe, "sample_d3d11.vcxproj", "/m:1", "/nodeReuse:false", "/nologo",
                    "/v:m", "/p:Configuration=Release", "/p:Platform=x64",
                    "/p:PlatformToolset=v143", "/p:WindowsTargetPlatformVersion=10.0",
                    "/p:TreatWarningAsError=false", f"/p:SolutionDir={project}/"],
                   cwd=project, check=True)
    output = build / "samples/bin/win64"
    shutil.copyfile(build / "redist/win64/GFSDK_FaceWorks.win64.dll", output / "GFSDK_FaceWorks.win64.dll")


def displayed(rgb):
    x = np.maximum(rgb - 0.004, 0.0)
    return np.rint(255 * (x * (6.2 * x + 0.5)) / (x * (6.2 * x + 1.7) + 0.06)).astype("uint8")


def reference_rows(shots):
    rows = []
    for shot in shots:
        coords = [x * 100 for x in (*shot["eye"], *shot["target"])]
        rows.append(" ".join(map(str, [int(shot["model"] == "lee"), *coords,
                                       shot["fov"], *shot["light"]])))
    return "\n".join(rows)


def run(work, rebuild):
    src = checkout(work)
    build = work / "reference-build"
    if rebuild:
        build_reference(src, build)
    exe = build / "samples/bin/win64/sample_d3d11.exe"
    shots = list(conditions())
    dest = work / "nvidia"
    dest.mkdir(exist_ok=True)
    (dest / "shots.txt").write_text(reference_rows(shots), encoding="ascii")
    subprocess.run([exe], cwd=dest, check=True, timeout=150,
                   env=dict(os.environ, FACEWORKS_MEDIA=str(src / "samples/media") + "\\"))
    for i, shot in enumerate(shots):
        raw = dest / f"capture-{i}.rgba16f"
        img = np.fromfile(raw, "<f2").reshape(SIZE[1], SIZE[0], 4)[:, :, :3].astype("f")
        if not np.isfinite(img).all() or img.std() < 0.001:
            raise ValueError(f"invalid reference image: {shot['name']}")
        name = dest / shot["name"]
        raw.replace(name.with_suffix(".rgba16f"))
        Image.fromarray(displayed(img)).save(name.with_suffix(".png"))
        print(shot["name"], img.mean(), img.max())


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("work", type=Path)
    cli.add_argument("--build", action="store_true")
    args = cli.parse_args()
    run(args.work.resolve(), args.build)
