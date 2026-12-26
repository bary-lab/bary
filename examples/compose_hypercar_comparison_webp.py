#!/usr/bin/env python3
"""
Bary Studio v2.3.9+ Side-by-Side Animated Comparison WebP:
LEFT:  `bary-pro` (3.8 MiB engine + Intel OIDN 2.5.1, Apple M5 Metal, 32 SPP)
RIGHT: Blender 5.3.1 Cycles (Metal GPU, 32 SPP) on the EXACT SAME Cinema Hypercar CAD scene!

Produces `docs/assets/v24_hypercar_vs_blender.webp` (30 smooth tracking frames, 1280x360 side-by-side).
"""

import json
import shutil
import subprocess
import time
from pathlib import Path

BARY_REPO = Path("/Users/shuai/Desktop/FE/WorkSpace/bary")
HC_ROOT = Path("/Users/shuai/Desktop/FE/WorkSpace/bary_vs_blender_benchmark/cinema_hypercar")


class DirectMcpClient:
    def __init__(self, binary: Path):
        self.proc = subprocess.Popen(
            [str(binary), "mcp", "--stdio", "--full-tools"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.req_id = 0
        self._rpc("initialize", {})

    def _rpc(self, method: str, params: dict):
        self.req_id += 1
        msg = {"jsonrpc": "2.0", "id": self.req_id, "method": method, "params": params}
        assert self.proc.stdin and self.proc.stdout
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            err = self.proc.stderr.read() if self.proc.stderr else ""
            raise RuntimeError(f"MCP closed unexpectedly: {err}")
        resp = json.loads(line)
        if resp.get("error"):
            raise RuntimeError(f"RPC error: {resp['error']}")
        return resp["result"]

    def call(self, name: str, arguments: dict):
        res = self._rpc("tools/call", {"name": name, "arguments": arguments})
        if res.get("isError"):
            raise RuntimeError(f"Tool '{name}' failed: {res['content']}")
        return json.loads(res["content"][0]["text"])

    def close(self):
        if self.proc.stdin:
            self.proc.stdin.close()
        self.proc.wait(timeout=15)


def interp_keyframes(kfs, t_sec):
    if t_sec <= kfs[0]["time"]:
        return kfs[0]["position"], kfs[0]["target"]
    for i in range(len(kfs) - 1):
        a, b = kfs[i], kfs[i + 1]
        if a["time"] <= t_sec <= b["time"]:
            u = (t_sec - a["time"]) / max(b["time"] - a["time"], 1e-6)
            pos = [a["position"][j] * (1.0 - u) + b["position"][j] * u for j in range(3)]
            tgt = [a["target"][j] * (1.0 - u) + b["target"][j] * u for j in range(3)]
            return pos, tgt
    return kfs[-1]["position"], kfs[-1]["target"]


def main():
    bin_path = BARY_REPO / "target" / "release-lite" / "bary-pro"
    m = json.loads((HC_ROOT / "cinema_manifest.json").read_text())
    bl_frames_dir = HC_ROOT / "out_blender" / "frames"
    out_webp = BARY_REPO / "docs" / "assets" / "v24_hypercar_vs_blender.webp"
    out_preview = BARY_REPO / "docs" / "assets" / "v24_hypercar_anim_preview.png"

    tmp_dir = Path("/Users/shuai/.gemini/antigravity/brain/7c8d2b0e-0b1e-4fc4-a3d6-b925a81f30c0/scratch/hc_ab_frames")
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    (tmp_dir / "bary").mkdir(parents=True, exist_ok=True)
    (tmp_dir / "ab").mkdir(parents=True, exist_ok=True)

    # Render 30 evenly spaced frames (frame 0, 2, 4, ..., 58) from the exact 60-frame tracking shot!
    indices = list(range(0, 60, 2))
    fps = float(m["video_config"]["fps"])

    c = DirectMcpClient(bin_path)
    t0 = time.perf_counter()
    try:
        c.call("scene_clear", {"reset_studio": False})
        c.call("io_import", {"path": m["glb_path"]})
        mat_ids = {}
        for mdef in m["materials"]:
            res = c.call("cinema_create_material", mdef)
            mat_ids[mdef["name"]] = res["material_id"]
        summary = c.call("scene_summary", {})
        ent_by_name = {}
        cmds = []
        for ent in summary["entities"]:
            ename = ent["name"]
            ent_by_name[ename] = ent
            mname = m["entity_materials"].get(ename)
            if not mname:
                for k, v in m["entity_materials"].items():
                    if ename.startswith(k):
                        mname = v
                        break
            if mname and mname in mat_ids:
                cmds.append({"op": "assign_material", "entity_id": ent["entity_id"], "material_id": mat_ids[mname]})
        c.call("scene_batch", {"label": "Assign Hypercar Mats", "commands": cmds})
        c.call("cinema_set_environment", m["environment"])
        for ldef in m["lights"]:
            c.call("cinema_add_area_light", ldef)
        hc = m["hero_camera"]
        c.call("camera_update", {"position": hc["position"], "target": hc["target"], "fov_y_deg": hc["fov_y_deg"]})

        # Warmup
        c.call("pathtrace_render", {"width": 256, "height": 144, "samples": 4, "max_bounces": 4, "denoise": True, "neural_denoiser": True, "include_image": False})

        t_seq0 = time.perf_counter()
        wheel_eids = [ent_by_name[w]["entity_id"] for w in m["spinning_wheels"] if w in ent_by_name]
        for out_i, fi in enumerate(indices):
            t_sec = fi / fps
            pos, tgt = interp_keyframes(m["video_cameras"], t_sec)
            if wheel_eids:
                wcmds = [
                    {"op": "transform_entity", "entity_id": wid, "rotation_deg": [-240.0 * t_sec, 0.0, 0.0]}
                    for wid in wheel_eids
                ]
                c.call("scene_batch", {"label": f"Spin wheels f{fi}", "commands": wcmds})
            c.call("camera_update", {"position": pos, "target": tgt, "fov_y_deg": hc["fov_y_deg"]})
            bp = tmp_dir / "bary" / f"bary_{out_i:03d}.png"
            r = c.call("pathtrace_render", {
                "width": 640, "height": 360, "samples": 32, "max_bounces": 8,
                "denoise": True, "neural_denoiser": True,
                "aperture": 0.014, "focus_distance": 4.8,
                "frame_index": out_i,
                "camera_position": pos, "camera_target": tgt,
                "save_path": str(bp), "include_image": False,
            })
            if out_i in (0, 10, 20, 29):
                print(f"  [Hypercar AB] frame {fi:02d}/58: {r.get('render_ms', 0):.0f} ms")
        seq_s = time.perf_counter() - t_seq0
        print(f"[Hypercar AB] Rendered 30 bary-pro frames in {seq_s:.1f}s ({seq_s/len(indices):.2f}s/frame)")
    finally:
        c.close()

    # Compose crisp 1280x360 Side-by-Side frames (LEFT: bary-pro, RIGHT: Blender 5.3.1 Cycles) with divider!
    compose_code = f"""
import bpy, numpy as np
from pathlib import Path
b_dir = Path({str(tmp_dir / 'bary')!r})
l_dir = Path({str(bl_frames_dir)!r})
o_dir = Path({str(tmp_dir / 'ab')!r})
indices = {indices!r}
def load_resize(p, tw, th):
    img = bpy.data.images.load(str(p))
    w, h = img.size
    a = np.array(img.pixels[:], dtype=np.float32).reshape(h, w, 4)[::-1, :, :3]
    bpy.data.images.remove(img)
    if (w, h) != (tw, th):
        ys = np.linspace(0, h - 1, th).astype(int)
        xs = np.linspace(0, w - 1, tw).astype(int)
        a = a[ys][:, xs]
    return np.clip(a, 0.0, 1.0)
def save(a, p):
    h, w, _ = a.shape
    rgba = np.ones((h, w, 4), dtype=np.float32)
    rgba[:, :, :3] = np.clip(a[::-1], 0.0, 1.0)
    img = bpy.data.images.new('ab', width=w, height=h, alpha=True)
    img.pixels = rgba.ravel(); img.filepath_raw = str(p); img.file_format = 'PNG'; img.save()
    bpy.data.images.remove(img)
gap = np.full((360, 4, 3), 0.15, dtype=np.float32)
for i, fi in enumerate(indices):
    left = load_resize(b_dir / f'bary_{{i:03d}}.png', 640, 360)
    right = load_resize(l_dir / f'frame_{{fi:04d}}.png', 640, 360)
    save(np.concatenate([left, gap, right], axis=1), o_dir / f'ab_{{i:03d}}.png')
print('Composed', len(indices), 'side-by-side AB frames')
"""
    subprocess.run(["/opt/homebrew/bin/blender", "--background", "--python-expr", compose_code], check=True)
    shutil.copy2(tmp_dir / "ab" / "ab_014.png", out_preview)

    # Ping-pong seamless loop (0..29..1) OR smooth forward tracking shot (30 frames @ 15 FPS = 2.0s)
    ab_frames = sorted((tmp_dir / "ab").glob("ab_*.png"))
    cmd = ["/opt/homebrew/bin/img2webp", "-loop", "0", "-mixed", "-q", "80", "-m", "4"]
    for fp in ab_frames:
        cmd += ["-d", "65", str(fp)]
    cmd += ["-o", str(out_webp)]
    subprocess.run(cmd, check=True)
    print(f"[Hypercar AB] Encoded {out_webp} ({out_webp.stat().st_size/1024:.1f} KiB)")
    shutil.rmtree(tmp_dir)


if __name__ == "__main__":
    main()
