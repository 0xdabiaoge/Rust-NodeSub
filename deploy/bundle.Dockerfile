ARG BASE=nodesub:base
FROM ${BASE}
LABEL org.nodesub.agents="v1"
COPY agent-amd64 agent-amd64.sha256 agent-arm64 agent-arm64.sha256 /opt/agents/
