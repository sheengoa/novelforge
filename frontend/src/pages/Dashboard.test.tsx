import { render, screen } from "@testing-library/react";

import { Dashboard } from "./Dashboard";

describe("Dashboard", () => {
  it("renders the workbench smoke content", () => {
    render(<Dashboard />);

    expect(
      screen.getByRole("heading", { name: "NovelForge Workbench" }),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Continue writing" })).toBeTruthy();
    expect(screen.getByText("Risk")).toBeTruthy();
    expect(screen.getByText("90")).toBeTruthy();
  });
});
