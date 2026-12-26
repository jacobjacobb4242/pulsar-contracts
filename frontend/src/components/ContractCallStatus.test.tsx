// @vitest-environment jsdom
import React from "react";
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { LoadingButton } from "./ContractCallStatus";

afterEach(cleanup);

describe("LoadingButton accessibility", () => {
  it("is announced as busy and is not dimmed while loading", () => {
    render(<LoadingButton loading loadingLabel="Submitting…">Pay</LoadingButton>);
    const button = screen.getByRole("button", { name: "Submitting, please wait" });
    expect(button.getAttribute("aria-busy")).toBe("true");
    expect(button.hasAttribute("disabled")).toBe(true);
    expect(button.className).toContain("animate-pulse");
    expect(button.className).not.toContain("opacity-50");
  });

  it("is dimmed but not busy when only disabled", () => {
    render(<LoadingButton loading={false} disabled>Pay</LoadingButton>);
    const button = screen.getByRole("button", { name: "Pay" });
    expect(button.hasAttribute("aria-busy")).toBe(false);
    expect(button.hasAttribute("aria-label")).toBe(false);
    expect(button.className).toContain("disabled:opacity-50");
    expect(button.className).not.toContain("animate-pulse");
  });
});
