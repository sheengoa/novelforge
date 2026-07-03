import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { AgentStatusIndicator } from "./AgentStatusIndicator";

describe("AgentStatusIndicator", () => {
  it("renders compact agent states", () => {
    render(
      <AgentStatusIndicator
        agents={[
          { kind: "Director", status: "working" },
          { kind: "Writer", status: "idle" },
          { kind: "Auditor", status: "waiting" },
        ]}
      />,
    );

    expect(screen.getByText("Director")).toBeTruthy();
    expect(screen.getByText("working")).toBeTruthy();
    expect(screen.getByText("Writer")).toBeTruthy();
    expect(screen.getByText("idle")).toBeTruthy();
    expect(screen.getByText("Auditor")).toBeTruthy();
    expect(screen.getByText("waiting")).toBeTruthy();
  });

  it("shows agent details when a status is clicked", () => {
    render(
      <AgentStatusIndicator
        agents={[
          { kind: "Director", status: "working" },
          { kind: "Writer", status: "waiting" },
        ]}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Director working" }));

    const detail = screen.getByRole("region", { name: "Agent 状态详情" });
    expect(within(detail).getByText("当前 Agent")).toBeTruthy();
    expect(within(detail).getByText("Director")).toBeTruthy();
    expect(within(detail).getByText("working")).toBeTruthy();
  });
});
