import { describe, expect, it, vi } from "vitest";
import workflow from "../../.github/workflows/release.yml?raw";
import updaterCaps from "../../src-tauri/capabilities/updater.json";
import { createUpdater, type UpdateState } from "./update";
import { createUpdateService, DOWNLOAD_TIMEOUT_MS } from "./update-service";

describe("updater capability", () => {
  it("grants updater check, download-and-install, and core:resources:allow-close for Update.close()", () => {
    expect(updaterCaps.permissions).toContain("updater:allow-check");
    expect(updaterCaps.permissions).toContain("updater:allow-download-and-install");
    expect(updaterCaps.permissions).toContain("core:resources:allow-close");
  });
});

describe("release updater overlay", () => {
  it("passes the generated overlay relative to the action's repository-root projectPath", () => {
    const written = workflow.match(/Set-Content -Encoding utf8 ([^\s]+)/)?.[1];
    const passed = workflow.match(/args=--config ([^\s"]+)/)?.[1];
    expect(workflow).toMatch(/projectPath: \./);
    expect(written).toBe("src-tauri/gen/updater.conf.json");
    expect(passed).toBe(written);
  });

  it("builds Linux deb and AppImage packages after Windows with the same overlay path", () => {
    const linuxJob = workflow.split(/\n  linux:\n/)[1]?.split(/\n  macos:\n/)[0];
    expect(linuxJob).toBeDefined();
    expect(linuxJob).toMatch(/needs: \[windows\]/);
    expect(linuxJob).toMatch(/runs-on: ubuntu-22\.04/);
    expect(linuxJob).toMatch(/projectPath: \./);
    const written = linuxJob.match(/out = Path\("([^"]+)"\)/)?.[1];
    const passed = linuxJob.match(/args=--bundles deb,appimage --config ([^\s\\"]+)/)?.[1];
    expect(written).toBe("src-tauri/gen/updater.conf.json");
    expect(passed).toBe(written);
  });

  it("builds the universal macOS app and dmg last, after Windows and Linux, with the same overlay path", () => {
    const macosJob = workflow.split(/\n  macos:\n/)[1];
    expect(macosJob).toBeDefined();
    // After linux too: the jobs update latest.json one at a time, never concurrently.
    expect(macosJob).toMatch(/needs: \[windows, linux\]/);
    expect(macosJob).toMatch(/runs-on: macos-latest/);
    expect(macosJob).toMatch(/projectPath: \./);
    const written = macosJob.match(/out = Path\("([^"]+)"\)/)?.[1];
    const passed = macosJob.match(/args=--bundles app,dmg --target universal-apple-darwin --config ([^\s\\"]+)/)?.[1];
    expect(written).toBe("src-tauri/gen/updater.conf.json");
    expect(passed).toBe(written);
  });

  it("uses uploadUpdaterJson in every release job without stale includeUpdaterJson", () => {
    const uploadMatches = workflow.match(/uploadUpdaterJson:\s*true/g) ?? [];
    expect(uploadMatches).toHaveLength(3);
    expect(workflow).not.toMatch(/includeUpdaterJson/);
  });

  it("passes optional OAuth client IDs from repository variables to every release build step", () => {
    const [windowsJob, rest] = workflow.split(/\n  linux:\n/);
    const [linuxJob, macosJob] = rest.split(/\n  macos:\n/);
    for (const job of [windowsJob, linuxJob, macosJob]) {
      expect(job).toContain("MINDY_GOOGLE_CLIENT_ID: ${{ vars.MINDY_GOOGLE_CLIENT_ID }}");
      expect(job).toContain("MINDY_GOOGLE_CLIENT_SECRET: ${{ secrets.MINDY_GOOGLE_CLIENT_SECRET }}");
      expect(job).toContain("MINDY_MICROSOFT_CLIENT_ID: ${{ vars.MINDY_MICROSOFT_CLIENT_ID }}");
    }
  });
});

describe("update service", () => {
  it("fails closed and never checks if trust is absent", async () => {
    const check = vi.fn();
    const service = createUpdateService({ configured: async () => false, check });
    await service.start();
    await service.check();
    expect(check).not.toHaveBeenCalled();
    expect(service.state.status).toBe("unconfigured");
  });

  it("checks on startup and only downloads after confirmation", async () => {
    const downloadAndInstall = vi.fn();
    const close = vi.fn();
    const check = vi.fn().mockResolvedValue({ version: "2.0.0", downloadAndInstall, close });
    const service = createUpdateService({ configured: async () => true, check });
    await service.start();
    expect(check).toHaveBeenCalledOnce();
    expect(downloadAndInstall).not.toHaveBeenCalled();
    await service.install();
    expect(downloadAndInstall).toHaveBeenCalledOnce();
  });

  it("closes a previous update before a manual recheck", async () => {
    const close = vi.fn().mockResolvedValue(undefined);
    const check = vi.fn().mockResolvedValueOnce({ version: "2", close, downloadAndInstall: vi.fn() }).mockResolvedValueOnce(null);
    const service = createUpdateService({ configured: async () => true, check });
    await service.start();
    await service.check();
    expect(close).toHaveBeenCalledOnce();
    expect(service.state.status).toBe("current");
  });

  it("still rechecks cleanly if closing a previous update resource fails", async () => {
    const close = vi.fn().mockRejectedValue(new Error("resources.close not allowed"));
    const check = vi
      .fn()
      .mockResolvedValueOnce({ version: "1.2.0", close, downloadAndInstall: vi.fn() })
      .mockResolvedValueOnce({ version: "1.2.1", close: vi.fn().mockResolvedValue(undefined), downloadAndInstall: vi.fn() });
    const service = createUpdateService({ configured: async () => true, check });
    await service.start();
    await service.check();
    expect(close).toHaveBeenCalledOnce();
    expect(check).toHaveBeenCalledTimes(2);
    expect(service.state).toEqual({ status: "available", version: "1.2.1" });
  });

  it("passes an explicit download timeout and emits downloading/applying progress events", async () => {
    const states: UpdateState[] = [];
    const downloadAndInstall = vi.fn(async (onEvent?: (event: unknown) => void, _options?: { timeout?: number }) => {
      onEvent?.({ event: "Started", data: { contentLength: 1000 } });
      onEvent?.({ event: "Progress", data: { chunkLength: 250 } });
      onEvent?.({ event: "Progress", data: { chunkLength: 750 } });
      onEvent?.({ event: "Finished" });
    });
    const check = vi.fn().mockResolvedValue({ version: "1.2.1", close: vi.fn(), downloadAndInstall });
    const service = createUpdateService({ configured: async () => true, check }, state => states.push(state));
    await service.start();
    await service.install();
    expect(downloadAndInstall).toHaveBeenCalledOnce();
    const [onEvent, options] = downloadAndInstall.mock.calls[0];
    expect(typeof onEvent).toBe("function");
    expect(options).toEqual({ timeout: DOWNLOAD_TIMEOUT_MS });
    expect(DOWNLOAD_TIMEOUT_MS).toBeGreaterThanOrEqual(60_000);
    const installingStates = states.filter((s): s is Extract<UpdateState, { status: "installing" }> => s.status === "installing");
    expect(installingStates).toEqual([
      { status: "installing", progress: { phase: "downloading", downloaded: 0, total: null } },
      { status: "installing", progress: { phase: "downloading", downloaded: 0, total: 1000 } },
      { status: "installing", progress: { phase: "downloading", downloaded: 250, total: 1000 } },
      { status: "installing", progress: { phase: "downloading", downloaded: 1000, total: 1000 } },
      { status: "installing", progress: { phase: "applying", downloaded: 1000, total: 1000 } },
    ]);
    expect(service.state.status).toBe("installed");
  });

  it("reports check, download, and install failures distinctly to onFailure", async () => {
    const onFailure = vi.fn();
    const failDownload = vi.fn(async () => {
      throw new Error("timed out");
    });
    const failApply = vi.fn(async (onEvent?: (event: unknown) => void) => {
      onEvent?.({ event: "Started", data: { contentLength: 500 } });
      onEvent?.({ event: "Progress", data: { chunkLength: 500 } });
      onEvent?.({ event: "Finished" });
      throw new Error("signature mismatch");
    });
    const check = vi
      .fn()
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce({ version: "1.2.1", close: vi.fn().mockResolvedValue(undefined), downloadAndInstall: failDownload })
      .mockResolvedValueOnce({ version: "1.2.1", close: vi.fn().mockResolvedValue(undefined), downloadAndInstall: failApply });
    const service = createUpdateService({ configured: async () => true, check, onFailure });
    await service.start();
    expect(onFailure).toHaveBeenLastCalledWith("check");
    expect(service.state).toEqual({ status: "error", error: { kind: "update_failed", detail: "check" } });

    await service.check();
    await service.install();
    expect(onFailure).toHaveBeenLastCalledWith("download");
    expect(service.state).toEqual({ status: "error", error: { kind: "update_failed", detail: "install" } });

    await service.check();
    await service.install();
    expect(onFailure).toHaveBeenLastCalledWith("install");
    expect(service.state).toEqual({ status: "error", error: { kind: "update_failed", detail: "install" } });
  });
});

describe("updates", () => {
  it("does not check when trust is not configured", async () => {
    const check = vi.fn();
    const updater = createUpdater({ configured: false, check, install: vi.fn() });
    await updater.check();
    expect(check).not.toHaveBeenCalled();
    expect(updater.state.status).toBe("unconfigured");
  });

  it("requires explicit confirmation before installing an available update", async () => {
    const install = vi.fn().mockResolvedValue(undefined);
    const updater = createUpdater({ configured: true, check: vi.fn().mockResolvedValue({ version: "2.0.0" }), install });
    await updater.check();
    expect(updater.state).toEqual({ status: "available", version: "2.0.0" });
    expect(install).not.toHaveBeenCalled();
    await updater.install();
    expect(install).toHaveBeenCalledOnce();
  });

  it("reports no update and failures without installing", async () => {
    const install = vi.fn();
    const check = vi.fn().mockResolvedValueOnce(null).mockRejectedValueOnce(new Error("offline"));
    const updater = createUpdater({ configured: true, check, install });
    await updater.check();
    expect(updater.state.status).toBe("current");
    await updater.install();
    expect(install).not.toHaveBeenCalled();
    await updater.check();
    expect(updater.state).toEqual({ status: "error", error: { kind: "update_failed", detail: "check" } });
  });
});
