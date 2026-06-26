import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Settings } from "./Settings";

describe("Settings", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("shows credential state unavailable when settings cannot be fetched", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("settings unavailable"),
      }),
    );

    render(<Settings />);

    expect((await screen.findByRole("alert")).textContent).toContain("Settings unavailable");
    expect(screen.getByText("Credential state unavailable")).toBeTruthy();
    expect(screen.queryByText("No API key is configured for this provider.")).toBeNull();
  });
});
