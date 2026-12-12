import { describe, expect, it, vi } from "vitest";
import workflow from "../../.github/workflows/release.yml?raw";
import { createUpdater } from "./update";
import { createUpdateService } from "./update-service";

describe("release updater overlay", () => {
  it("passes the generated overlay relative to the action's repository-root projectPath", () => {
    const written = workflow.match(/Set-Content -Encoding utf8 ([^\s]+)/)?.[1];
    const passed = workflow.match(/args=--config ([^\s"]+)/)?.[1];
    expect(workflow).toMatch(/projectPath: \./);
    expect(written).toBe("src-tauri/gen/updater.conf.json");
    expect(passed).toBe(written);
  });

  it("builds Linux deb and AppImage packages after Windows with the same overlay path", () => {
    const linuxJob = workflow.split(/\n  linux:\n/)[1];
    expect(linuxJob).toBeDefined();
    expect(linuxJob).toMatch(/needs: \[windows\]/);
    expect(linuxJob).toMatch(/runs-on: ubuntu-22\.04/);
    expect(linuxJob).toMatch(/projectPath: \./);
    const written = linuxJob.match(/out = Path\("([^"]+)"\)/)?.[1];
    const passed = linuxJob.match(/args=--bundles deb,appimage --config ([^\s\\"]+)/)?.[1];
    expect(written).toBe("src-tauri/gen/updater.conf.json");
    expect(passed).toBe(written);
  });

  it("uses uploadUpdaterJson in both release jobs without stale includeUpdaterJson", () => {
    const uploadMatches = workflow.match(/uploadUpdaterJson:\s*true/g) ?? [];
    expect(uploadMatches).toHaveLength(2);
    expect(workflow).not.toMatch(/includeUpdaterJson/);
  });

  it("passes optional OAuth client IDs from repository variables to both release build steps", () => {
    const [windowsJob, linuxJob] = workflow.split(/\n  linux:\n/);
    for (const job of [windowsJob, linuxJob]) {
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
