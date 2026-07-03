import { useState } from "react";

export type AgentStatus = {
  kind: string;
  status: string;
};

type AgentStatusIndicatorProps = {
  agents: AgentStatus[];
};

export function AgentStatusIndicator({ agents }: AgentStatusIndicatorProps) {
  const [selectedAgent, setSelectedAgent] = useState<AgentStatus | null>(null);

  return (
    <>
      <div className="flex flex-wrap items-center gap-2" aria-label="Agent 状态">
        {agents.map((agent) => (
          <button
            key={`${agent.kind}-${agent.status}`}
            type="button"
            aria-label={`${agent.kind} ${agent.status}`}
            onClick={() => setSelectedAgent(agent)}
            className="focus-ring flex h-9 items-center gap-2 rounded-md border border-border bg-surface-raised px-3 text-xs font-semibold"
          >
            <span className="text-foreground">{agent.kind}</span>
            <span className="rounded-full bg-muted px-2 py-0.5 text-muted-foreground">
              {agent.status}
            </span>
          </button>
        ))}
      </div>
      {selectedAgent ? (
        <div
          role="region"
          aria-label="Agent 状态详情"
          className="mt-2 rounded-md border border-border bg-surface px-3 py-2 text-xs"
        >
          <p className="font-semibold text-muted-foreground">当前 Agent</p>
          <p className="mt-1 font-semibold text-foreground">{selectedAgent.kind}</p>
          <p className="mt-1 text-muted-foreground">{selectedAgent.status}</p>
        </div>
      ) : null}
    </>
  );
}
