import clsx from "clsx";
import { useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";

/**
 * A blocky Minecraft player drawn with a tiny software 3D renderer on a 2D
 * canvas. No WebGL and no CSS 3D: WebKitGTK flattens preserve-3d trees, which
 * made the old rig render as a flat plane showing the player's back. Projecting
 * and painter-sorting ~40 textured faces ourselves costs almost nothing and
 * always looks right.
 */

type Uv = [number, number];
type Face = "front" | "back" | "left" | "right" | "top" | "bottom";

interface PartSpec {
  w: number;
  h: number;
  d: number;
  /** centre in model space: x right, y up (feet at 0), z towards the viewer */
  x: number;
  y: number;
  z: number;
  uv: Record<Face, Uv>;
  overlay?: Record<Face, Uv>;
}

const HEAD_UV: Record<Face, Uv> = {
  front: [8, 8],
  back: [24, 8],
  left: [16, 8],
  right: [0, 8],
  top: [8, 0],
  bottom: [16, 0],
};
const HEAD_OVERLAY: Record<Face, Uv> = {
  front: [40, 8],
  back: [56, 8],
  left: [48, 8],
  right: [32, 8],
  top: [40, 0],
  bottom: [48, 0],
};

const BODY_UV: Record<Face, Uv> = {
  front: [20, 20],
  back: [32, 20],
  left: [28, 20],
  right: [16, 20],
  top: [20, 16],
  bottom: [28, 16],
};
const BODY_OVERLAY: Record<Face, Uv> = {
  front: [20, 36],
  back: [32, 36],
  left: [28, 36],
  right: [16, 36],
  top: [20, 32],
  bottom: [28, 32],
};

const ARM_RIGHT_UV: Record<Face, Uv> = {
  front: [44, 20],
  back: [52, 20],
  left: [48, 20],
  right: [40, 20],
  top: [44, 16],
  bottom: [48, 16],
};
const ARM_RIGHT_OVERLAY: Record<Face, Uv> = {
  front: [44, 36],
  back: [52, 36],
  left: [48, 36],
  right: [40, 36],
  top: [44, 32],
  bottom: [48, 32],
};

const ARM_LEFT_UV: Record<Face, Uv> = {
  front: [36, 52],
  back: [44, 52],
  left: [40, 52],
  right: [32, 52],
  top: [36, 48],
  bottom: [40, 48],
};
const ARM_LEFT_OVERLAY: Record<Face, Uv> = {
  front: [52, 52],
  back: [60, 52],
  left: [56, 52],
  right: [48, 52],
  top: [52, 48],
  bottom: [56, 48],
};

const LEG_RIGHT_UV: Record<Face, Uv> = {
  front: [4, 20],
  back: [12, 20],
  left: [8, 20],
  right: [0, 20],
  top: [4, 16],
  bottom: [8, 16],
};
const LEG_RIGHT_OVERLAY: Record<Face, Uv> = {
  front: [4, 36],
  back: [12, 36],
  left: [8, 36],
  right: [0, 36],
  top: [4, 32],
  bottom: [8, 32],
};

const LEG_LEFT_UV: Record<Face, Uv> = {
  front: [20, 52],
  back: [28, 52],
  left: [24, 52],
  right: [16, 52],
  top: [16, 48],
  bottom: [24, 48],
};
const LEG_LEFT_OVERLAY: Record<Face, Uv> = {
  front: [4, 52],
  back: [12, 52],
  left: [8, 52],
  right: [0, 52],
  top: [0, 48],
  bottom: [8, 48],
};

interface Vec3 {
  x: number;
  y: number;
  z: number;
}

interface PosedPart extends PartSpec {
  /** swing around the shoulder/hip in degrees */
  swing: number;
  /** overlay layers are drawn on this part */
  hasOverlay: boolean;
  /** width used by the overlay texture, since slim arms are 3px wide */
  overlayW: number;
}

/** Corners of one face in part-local space, clockwise when seen from outside. */
function faceCorners(face: Face, w: number, h: number, d: number): Vec3[] {
  const x = w / 2;
  const y = h / 2;
  const z = d / 2;
  switch (face) {
    case "front":
      return [
        { x: -x, y, z },
        { x, y, z },
        { x, y: -y, z },
        { x: -x, y: -y, z },
      ];
    case "back":
      return [
        { x, y, z: -z },
        { x: -x, y, z: -z },
        { x: -x, y: -y, z: -z },
        { x, y: -y, z: -z },
      ];
    case "right":
      return [
        { x, y, z: -z },
        { x, y, z },
        { x, y: -y, z },
        { x, y: -y, z: -z },
      ];
    case "left":
      return [
        { x: -x, y, z },
        { x: -x, y, z: -z },
        { x: -x, y: -y, z: -z },
        { x: -x, y: -y, z },
      ];
    case "top":
      return [
        { x: -x, y, z: -z },
        { x, y, z: -z },
        { x, y, z },
        { x: -x, y, z },
      ];
    case "bottom":
      return [
        { x: -x, y: -y, z },
        { x, y: -y, z },
        { x, y: -y, z: -z },
        { x: -x, y: -y, z: -z },
      ];
  }
}

function faceNormal(face: Face): Vec3 {
  switch (face) {
    case "front":
      return { x: 0, y: 0, z: 1 };
    case "back":
      return { x: 0, y: 0, z: -1 };
    case "right":
      return { x: 1, y: 0, z: 0 };
    case "left":
      return { x: -1, y: 0, z: 0 };
    case "top":
      return { x: 0, y: 1, z: 0 };
    case "bottom":
      return { x: 0, y: -1, z: 0 };
  }
}

function faceSize(face: Face, w: number, h: number, d: number): Uv {
  if (face === "top" || face === "bottom") return [w, d];
  if (face === "left" || face === "right") return [d, h];
  return [w, h];
}

function buildParts(slim: boolean, legacy: boolean): PosedPart[] {
  const armW = slim ? 3 : 4;
  return [
    {
      w: 8,
      h: 8,
      d: 8,
      x: 0,
      y: 28,
      z: 0,
      uv: HEAD_UV,
      overlay: legacy ? undefined : HEAD_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: 8,
    },
    {
      w: 8,
      h: 12,
      d: 4,
      x: 0,
      y: 18,
      z: 0,
      uv: BODY_UV,
      overlay: legacy ? undefined : BODY_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: 8,
    },
    {
      w: armW,
      h: 12,
      d: 4,
      x: -(4 + armW / 2),
      y: 18,
      z: 0,
      uv: ARM_RIGHT_UV,
      overlay: legacy ? undefined : ARM_RIGHT_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: armW,
    },
    {
      w: armW,
      h: 12,
      d: 4,
      x: 4 + armW / 2,
      y: 18,
      z: 0,
      uv: ARM_LEFT_UV,
      overlay: legacy ? undefined : ARM_LEFT_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: armW,
    },
    {
      w: 4,
      h: 12,
      d: 4,
      x: -2,
      y: 6,
      z: 0,
      uv: LEG_RIGHT_UV,
      overlay: legacy ? undefined : LEG_RIGHT_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: 4,
    },
    {
      w: 4,
      h: 12,
      d: 4,
      x: 2,
      y: 6,
      z: 0,
      uv: LEG_LEFT_UV,
      overlay: legacy ? undefined : LEG_LEFT_OVERLAY,
      swing: 0,
      hasOverlay: !legacy,
      overlayW: 4,
    },
  ];
}

function rotateX(point: Vec3, radians: number): Vec3 {
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  return {
    x: point.x,
    y: point.y * cos - point.z * sin,
    z: point.y * sin + point.z * cos,
  };
}

function rotateY(point: Vec3, radians: number): Vec3 {
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  return {
    x: point.x * cos + point.z * sin,
    y: point.y,
    z: -point.x * sin + point.z * cos,
  };
}

/** Affine texture mapping of one triangle (standard canvas 3D fragment). */
function drawTriangle(
  ctx: CanvasRenderingContext2D,
  image: CanvasImageSource,
  dest0: Vec3,
  dest1: Vec3,
  dest2: Vec3,
  src0: Uv,
  src1: Uv,
  src2: Uv,
) {
  const [sx0, sy0] = src0;
  const [sx1, sy1] = src1;
  const [sx2, sy2] = src2;
  const { x: dx0, y: dy0 } = dest0;
  const { x: dx1, y: dy1 } = dest1;
  const { x: dx2, y: dy2 } = dest2;

  const denom = sx0 * (sy2 - sy1) - sx1 * sy2 + sx2 * sy1 + (sx1 - sx2) * sy0;
  if (Math.abs(denom) < 1e-9) return;

  const m11 = -(sy0 * (dx2 - dx1) - sy1 * dx2 + sy2 * dx1 + (sy1 - sy2) * dx0) / denom;
  const m12 = (sy1 * dy2 + sy0 * (dy1 - dy2) - sy2 * dy1 + (sy2 - sy1) * dy0) / denom;
  const m21 = (sx0 * (dx2 - dx1) - sx1 * dx2 + sx2 * dx1 + (sx1 - sx2) * dx0) / denom;
  const m22 = -(sx1 * dy2 + sx0 * (dy1 - dy2) - sx2 * dy1 + (sx2 - sx1) * dy0) / denom;
  const tx =
    (sx0 * (sy2 * dx1 - sy1 * dx2) + sy0 * (sx1 * dx2 - sx2 * dx1) + (sx2 * sy1 - sx1 * sy2) * dx0) /
    denom;
  const ty =
    (sx0 * (sy2 * dy1 - sy1 * dy2) + sy0 * (sx1 * dy2 - sx2 * dy1) + (sx2 * sy1 - sx1 * sy2) * dy0) /
    denom;

  // Grow the clip triangle by ~1px from its centroid. The two triangles of a
  // face share a diagonal; without the overlap the antialiased clip edge leaves
  // a visible seam down the middle of every face.
  const centreX = (dx0 + dx1 + dx2) / 3;
  const centreY = (dy0 + dy1 + dy2) / 3;
  const grow = (px: number, py: number): [number, number] => {
    const ox = px - centreX;
    const oy = py - centreY;
    const length = Math.hypot(ox, oy) || 1;
    return [px + (ox / length) * 0.9, py + (oy / length) * 0.9];
  };
  const [gx0, gy0] = grow(dx0, dy0);
  const [gx1, gy1] = grow(dx1, dy1);
  const [gx2, gy2] = grow(dx2, dy2);

  ctx.save();
  ctx.beginPath();
  ctx.moveTo(gx0, gy0);
  ctx.lineTo(gx1, gy1);
  ctx.lineTo(gx2, gy2);
  ctx.closePath();
  ctx.clip();
  ctx.transform(m11, m12, m21, m22, tx, ty);
  ctx.drawImage(image, 0, 0);
  ctx.restore();
}

/** Draws one textured quad as two triangles. */
function drawQuad(
  ctx: CanvasRenderingContext2D,
  image: CanvasImageSource,
  dest: Vec3[],
  u: number,
  v: number,
  uw: number,
  vh: number,
) {
  const topLeft: Uv = [u, v];
  const topRight: Uv = [u + uw, v];
  const bottomRight: Uv = [u + uw, v + vh];
  const bottomLeft: Uv = [u, v + vh];
  drawTriangle(ctx, image, dest[0], dest[1], dest[2], topLeft, topRight, bottomRight);
  drawTriangle(ctx, image, dest[0], dest[2], dest[3], topLeft, bottomRight, bottomLeft);
}

const FACES: Face[] = ["front", "back", "left", "right", "top", "bottom"];

async function loadImage(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => resolve(null);
    image.src = url;
  });
}

export interface SkinInfo {
  url: string;
  slim: boolean;
  legacy: boolean;
}

/** Loads a skin URL and works out which model it uses. */
export function useSkinInfo(url: string | null | undefined): SkinInfo | null {
  const [info, setInfo] = useState<SkinInfo | null>(null);

  useEffect(() => {
    if (!url) {
      setInfo(null);
      return;
    }
    let cancelled = false;
    const image = new Image();
    image.onload = () => {
      if (cancelled) return;
      const width = image.naturalWidth || 64;
      const height = image.naturalHeight || 64;
      let slim = false;
      if (height >= 64) {
        try {
          const canvas = document.createElement("canvas");
          canvas.width = width;
          canvas.height = height;
          const context = canvas.getContext("2d");
          if (context) {
            context.drawImage(image, 0, 0);
            const arm = context.getImageData(54, 20, 1, 1).data[3];
            const leg = context.getImageData(46, 52, 1, 1).data[3];
            slim = arm === 0 && leg === 0;
          }
        } catch {
          slim = false;
        }
      }
      setInfo({ url, slim, legacy: height < 64 });
    };
    image.onerror = () => {
      if (!cancelled) setInfo(null);
    };
    image.src = url;
    return () => {
      cancelled = true;
    };
  }, [url]);

  return info;
}

export function PlayerRig({
  skin,
  size = 210,
  angle = -28,
  animate = true,
  spin = false,
  className,
  shadow = true,
}: {
  skin: SkinInfo | null;
  size?: number;
  angle?: number;
  animate?: boolean;
  /// Slowly turns the player; advanced inside the canvas loop, no React state.
  spin?: boolean;
  className?: string;
  shadow?: boolean;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  // Survives effect restarts (dragging updates `angle` every move), so pausing
  // the spin never snaps the model back to its pre-spin orientation.
  const spinYaw = useRef(0);

  useEffect(() => {
    let cancelled = false;
    setImage(null);
    if (!skin) return;
    void loadImage(skin.url).then((loaded) => {
      if (!cancelled) setImage(loaded);
    });
    return () => {
      cancelled = true;
    };
  }, [skin?.url]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const context = canvas.getContext("2d");
    if (!context) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.round(size * 0.82);
    const height = Math.round(size);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;

    const slim = skin?.slim ?? false;
    const legacy = skin?.legacy ?? false;
    const parts = buildParts(slim, legacy);
    const cameraZ = 96;
    // 32 model units should fill a little less than the canvas height
    const focal = (cameraZ * height * dpr) / 38;

    let frame = 0;
    let running = true;
    let last = 0;

    const project = (point: Vec3): Vec3 => {
      const depth = cameraZ - point.z;
      const scale = focal / Math.max(depth, 1);
      return {
        x: (width * dpr) / 2 + point.x * scale,
        y: (height * dpr) / 2 - point.y * scale,
        z: depth,
      };
    };

    const render = (time: number) => {
      if (!running) return;
      frame = requestAnimationFrame(render);
      // 30fps is plenty for a gentle idle pose and keeps CPU use tiny.
      if (time - last < 1000 / 30) return;
      const deltaSeconds = last > 0 ? Math.min(0.25, (time - last) / 1000) : 0;
      last = time;
      if (spin) {
        spinYaw.current = (spinYaw.current + deltaSeconds * 0.38) % (Math.PI * 2);
      }
      const seconds = time / 1000;
      const yaw = (angle * Math.PI) / 180 + spinYaw.current;
      const swing = animate ? Math.sin(seconds * 1.6) * 4.5 : 0;
      const bob = animate ? Math.sin(seconds * 1.6) * 0.6 : 0;

      context.setTransform(1, 0, 0, 1, 0, 0);
      context.clearRect(0, 0, canvas.width, canvas.height);
      if (!image) return;
      context.imageSmoothingEnabled = false;

      type RenderFace = {
        depth: number;
        corners: Vec3[];
        u: number;
        v: number;
        uw: number;
        vh: number;
        overlay: boolean;
      };
      const queue: RenderFace[] = [];

      parts.forEach((part, index) => {
        // arms swing opposite to the legs; the head stays steady
        let partSwing = 0;
        if (index === 2) partSwing = swing;
        if (index === 3) partSwing = -swing;
        if (index === 4) partSwing = -swing;
        if (index === 5) partSwing = swing;

        const pivotY = part.h / 2;
        const pivot: Vec3 = { x: 0, y: pivotY, z: 0 };
        const toModel = (local: Vec3): Vec3 => {
          const rotated = rotateX(
            { x: local.x, y: local.y - pivot.y, z: local.z },
            (partSwing * Math.PI) / 180,
          );
          const moved: Vec3 = {
            x: rotated.x + pivot.x + part.x,
            y: rotated.y + pivot.y + part.y + bob,
            z: rotated.z + part.z,
          };
          const yawed = rotateY(moved, yaw);
          // small forward tilt so the top of the head and the feet read as solid
          const tilted = rotateX(yawed, -0.08);
          return tilted;
        };
        const toCamera = (local: Vec3): Vec3 => {
          const modelPoint = toModel(local);
          const centered: Vec3 = { x: modelPoint.x, y: modelPoint.y - 16, z: modelPoint.z };
          return centered;
        };

        FACES.forEach((face) => {
          const [uw, vh] = faceSize(face, part.w, part.h, part.d);
          const base = part.uv[face];
          const local = faceCorners(face, part.w, part.h, part.d);
          const corners = local.map(toCamera);
          const normal = faceNormal(face);
          const rotatedNormal = rotateX(rotateY(normal, yaw), -0.08);
          const centre: Vec3 = {
            x: corners.reduce((sum, corner) => sum + corner.x, 0) / 4,
            y: corners.reduce((sum, corner) => sum + corner.y, 0) / 4,
            z: corners.reduce((sum, corner) => sum + corner.z, 0) / 4,
          };
          // camera sits at (0, 0, cameraZ); a face is visible when its normal
          // points towards it
          const viewX = -centre.x;
          const viewY = -centre.y;
          const viewZ = cameraZ - centre.z;
          const visible =
            rotatedNormal.x * viewX + rotatedNormal.y * viewY + rotatedNormal.z * viewZ > 0;
          if (!visible) return;

          const projected = corners.map(project);
          const depth = projected.reduce((sum, corner) => sum + corner.z, 0) / 4;
          queue.push({
            depth,
            corners: projected,
            u: base[0],
            v: base[1],
            uw,
            vh,
            overlay: false,
          });

          if (part.overlay && part.hasOverlay) {
            const overlayUv = part.overlay[face];
            const margin = 0.35;
            const overlayLocal = faceCorners(
              face,
              part.overlayW + margin * 2,
              part.h + margin * 2,
              part.d + margin * 2,
            );
            const overlayCorners = overlayLocal.map(toCamera).map(project);
            queue.push({
              depth: depth - 0.01,
              corners: overlayCorners,
              u: overlayUv[0],
              v: overlayUv[1],
              uw: faceSize(face, part.overlayW, part.h, part.d)[0],
              vh,
              overlay: true,
            });
          }
        });
      });

      queue.sort((a, b) => b.depth - a.depth);
      queue.forEach((face) => {
        drawQuad(context, image, face.corners, face.u, face.v, face.uw, face.vh);
      });
    };

    frame = requestAnimationFrame(render);

    const onVisibility = () => {
      if (document.hidden) {
        running = false;
        cancelAnimationFrame(frame);
      } else if (!running) {
        running = true;
        last = 0;
        frame = requestAnimationFrame(render);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      running = false;
      cancelAnimationFrame(frame);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [skin?.url, skin?.slim, skin?.legacy, image, size, angle, animate, spin]);

  if (!skin) {
    return (
      <div
        className={clsx("flex items-center justify-center", className)}
        style={{ height: size }}
      >
        <div
          className="rounded-full border border-[#2F313B]"
          style={{ width: size * 0.5, height: size * 0.5, background: "#1A1B21" }}
        />
      </div>
    );
  }

  return (
    <div
      className={clsx("relative select-none", className)}
      style={{ width: Math.round(size * 0.82), height: size }}
    >
      {shadow && (
        <div
          className="absolute left-1/2 rounded-[50%] bg-black/50 blur-md"
          style={{
            width: size * 0.46,
            height: size * 0.07,
            bottom: size * 0.01,
            transform: "translateX(-50%)",
          }}
        />
      )}
      <canvas ref={canvasRef} className="relative block" />
    </div>
  );
}

/** A small head-only render, used in lists and the account bar. */
export function PlayerHead({
  skin,
  size = 24,
  className,
}: {
  skin: SkinInfo | null;
  size?: number;
  className?: string;
}) {
  const unit = size / 8;
  if (!skin) {
    return (
      <div
        className={clsx("rounded-md bg-[#22232C]", className)}
        style={{ width: size, height: size }}
      />
    );
  }
  const style: CSSProperties = {
    position: "absolute",
    inset: 0,
    backgroundImage: `url(${skin.url})`,
    backgroundSize: `${64 * unit}px ${64 * unit}px`,
    backgroundPosition: `${-8 * unit}px ${-8 * unit}px`,
    imageRendering: "pixelated",
  };
  return (
    <div
      className={clsx("relative overflow-hidden rounded-md", className)}
      style={{ width: size, height: size, background: "#14151A" }}
    >
      <div style={style} />
      {!skin.legacy && (
        <div
          style={{
            ...style,
            backgroundPosition: `${-40 * unit}px ${-8 * unit}px`,
          }}
        />
      )}
    </div>
  );
}
