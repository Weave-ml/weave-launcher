import fs from "node:fs";
import http, { IncomingMessage, ServerResponse } from "node:http";
import path from "node:path";
import { iconPath, loadSettings, saveSettings, systemInfo, WORKSPACE_ROOT } from "./config";
import { installInstance, summarizeInstance } from "./install";
import { begin, fail, finish, job } from "./jobs";
import { launchInstance } from "./launch";
import { scanMods, toggleMod } from "./mods";
import { neoForgeVersions } from "./neoforge";
import { seriesFor } from "./engine";
import type { LauncherState } from "../shared/types";

const PORT = Number.parseInt(process.env.PORT ?? "", 10) || 8787;
const HOST = "127.0.0.1";
const DIST = path.join(WORKSPACE_ROOT, "dist");

const MIME: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".json": "application/json",
  ".woff2": "font/woff2",
};

function sendJson(response: ServerResponse, status: number, body: unknown): void {
  const payload = JSON.stringify(body);
  response.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  });
  response.end(payload);
}

function readBody(request: IncomingMessage): Promise<unknown> {
  return new Promise((resolve, reject) => {
    let data = "";
    request.on("data", (chunk) => {
      data += chunk;
      if (data.length > 1_000_000) {
        reject(new Error("Body too large"));
        request.destroy();
      }
    });
    request.on("end", () => {
      if (!data) return resolve({});
      try {
        resolve(JSON.parse(data));
      } catch (error) {
        reject(error);
      }
    });
    request.on("error", reject);
  });
}

function sameOrigin(request: IncomingMessage): boolean {
  const origin = request.headers.origin;
  if (!origin) return true;
  return origin === `http://${HOST}:${PORT}` || origin === `http://localhost:${PORT}`;
}

function state(): LauncherState {
  const settings = loadSettings();
  return {
    system: systemInfo(settings),
    settings,
    instance: summarizeInstance(),
    job,
    branding: { icon: iconPath() !== null },
  };
}

function serveStatic(request: IncomingMessage, response: ServerResponse): void {
  const url = new URL(request.url ?? "/", `http://${HOST}:${PORT}`);
  if (url.pathname === "/branding/icon.png") {
    const icon = iconPath();
    if (icon) {
      response.writeHead(200, { "Content-Type": "image/png", "Cache-Control": "no-cache" });
      fs.createReadStream(icon).pipe(response);
      return;
    }
    response.writeHead(404).end();
    return;
  }

  const relative = url.pathname === "/" ? "index.html" : url.pathname.replace(/^\/+/, "");
  const candidate = path.resolve(DIST, relative);
  if (!candidate.startsWith(DIST)) {
    response.writeHead(403).end();
    return;
  }
  const file = fs.existsSync(candidate) && fs.statSync(candidate).isFile()
    ? candidate
    : path.join(DIST, "index.html");
  if (!fs.existsSync(file)) {
    response.writeHead(503, { "Content-Type": "text/plain" });
    response.end("Launcher UI is not built. Run: npm run build");
    return;
  }
  response.writeHead(200, {
    "Content-Type": MIME[path.extname(file)] ?? "application/octet-stream",
    "Cache-Control": file.endsWith("index.html") ? "no-store" : "public, max-age=3600",
  });
  fs.createReadStream(file).pipe(response);
}

const server = http.createServer(async (request, response) => {
  const url = new URL(request.url ?? "/", `http://${HOST}:${PORT}`);

  try {
    if (url.pathname.startsWith("/api/")) {
      if (request.method === "POST" && !sameOrigin(request)) {
        return sendJson(response, 403, { error: "Cross-origin request refused" });
      }

      if (url.pathname === "/api/state" && request.method === "GET") {
        return sendJson(response, 200, state());
      }

      if (url.pathname === "/api/job" && request.method === "GET") {
        const since = Number.parseInt(url.searchParams.get("since") ?? "0", 10);
        return sendJson(response, 200, {
          job: { ...job, log: job.log.slice(Number.isFinite(since) ? since : 0) },
          next: job.log.length,
        });
      }

      if (url.pathname === "/api/install" && request.method === "POST") {
        if (job.running) return sendJson(response, 409, { error: "Another job is running" });
        const body = (await readBody(request)) as {
          mcVersion?: string;
          neoForgeVersion?: string;
          downloadAssets?: boolean;
        };
        const settings = saveSettings({
          mcVersion: body.mcVersion ?? loadSettings().mcVersion,
          neoForgeVersion: body.neoForgeVersion ?? loadSettings().neoForgeVersion,
          downloadAssets: body.downloadAssets ?? loadSettings().downloadAssets,
        });
        const java = systemInfo(settings).javaPath;
        if (!java) return sendJson(response, 400, { error: "No Java 21 runtime found" });
        begin("install");
        installInstance(settings, java)
          .then(() => finish("Instance ready"))
          .catch((error: Error) => fail(error.message));
        return sendJson(response, 202, { started: true });
      }

      if (url.pathname === "/api/launch" && request.method === "POST") {
        if (job.running) return sendJson(response, 409, { error: "Another job is running" });
        const started = launchInstance(loadSettings());
        return sendJson(response, 202, started);
      }

      if (url.pathname === "/api/mods" && request.method === "GET") {
        return sendJson(response, 200, scanMods());
      }

      if (url.pathname === "/api/mods/toggle" && request.method === "POST") {
        const body = (await readBody(request)) as { file?: string };
        if (!body.file) return sendJson(response, 400, { error: "file is required" });
        return sendJson(response, 200, { file: toggleMod(body.file) });
      }

      if (url.pathname === "/api/settings" && request.method === "POST") {
        const patch = (await readBody(request)) as Record<string, unknown>;
        return sendJson(response, 200, saveSettings(patch));
      }

      if (url.pathname === "/api/versions" && request.method === "GET") {
        const mc = url.searchParams.get("mc") ?? "1.21.1";
        const versions = await neoForgeVersions();
        const series = seriesFor(mc);
        return sendJson(response, 200, versions.filter((version) => version.startsWith(`${series}.`)));
      }

      return sendJson(response, 404, { error: "Unknown endpoint" });
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      response.writeHead(405).end();
      return;
    }
    serveStatic(request, response);
  } catch (error) {
    sendJson(response, 500, { error: (error as Error).message });
  }
});

server.listen(PORT, HOST, () => {
  console.log(`Weave Launcher listening on http://${HOST}:${PORT}`);
  console.log(`Instance: ${summarizeInstance().directory}`);
});
