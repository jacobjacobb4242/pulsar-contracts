// @vitest-environment jsdom
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCopyToClipboard } from "./useCopyToClipboard";

function setExecCommand(value: unknown) {
  Object.defineProperty(document, "execCommand", { configurable: true, value });
}

describe("useCopyToClipboard without the Clipboard API", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: undefined,
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    Reflect.deleteProperty(navigator, "clipboard");
    Reflect.deleteProperty(document, "execCommand");
  });

  it("copies the text through execCommand", async () => {
    let selected: string | undefined;
    const execCommand = vi.fn(() => {
      selected = document.querySelector("textarea")?.value;
      return true;
    });
    setExecCommand(execCommand);
    const { result } = renderHook(() => useCopyToClipboard());

    await act(() => result.current.copy("abc123"));

    expect(execCommand).toHaveBeenCalledWith("copy");
    expect(selected).toBe("abc123");
    expect(result.current.status).toBe("copied");
    expect(document.querySelector("textarea")).toBeNull();
  });

  it.each([
    ["returns false", () => false],
    [
      "throws",
      () => {
        throw new Error("blocked");
      },
    ],
    ["is unavailable", undefined],
  ])("reports an error when execCommand %s", async (_name, execCommand) => {
    setExecCommand(execCommand);
    const { result } = renderHook(() => useCopyToClipboard(500));

    await act(() => result.current.copy("abc123"));

    expect(result.current.status).toBe("error");
    expect(document.querySelector("textarea")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(500);
    });
    expect(result.current.status).toBe("idle");
  });
});
