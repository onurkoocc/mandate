export const ENTRY_MODULES = [
  "anthropic", "asks", "attention", "attestation", "classes", "cli", "connectors", "control", "decisions", "env", "gateway", "github", "journal-chain",
  "mask", "mcp-client", "notify", "package", "paths", "person", "review", "runtime", "schema", "testing", "tick", "views", "watch",
];

export const MOCKED_BY = { control: ["attention-acceptance.test.ts"] };

export const WRAPPED_HELPERS = ["egress-world"];

export const HELPER_FUNCTIONS = {
  control: ["connect", "runtimeOptions"],
  decisions: ["decisionId", "decisionKeysIn", "keyFileName", "newDecisionKey", "payloadOf", "privateKeyProblem", "promotionSubject", "readDecisionKey", "shownPackage", "signDecision"],
  "egress-world": ["adminPath", "dechunk", "http", "parseResponse", "portOf", "seenHeader", "sid", "upstream", "world"],
  "journal-chain": ["anchorStatement", "publicKeysIn"],
  runtime: ["buildPackage", "componentsOf", "refusingAdapters"],
  tick: ["sleep"],
};

export const CLASS_STEPS = [
  { module: "mcp-client", name: "McpClient", methods: ["listTools", "callTool"] },
  { module: "connectors", name: "Connectors", methods: ["tool", "bindAll", "fits", "call", "sample", "args", "named", "destination", "holds", "verifySchemas", "pins"] },
  { module: "connectors", name: "ConnectorWrite", methods: ["prepare", "execute", "reconcile"] },
  { module: "artifacts", name: "ArtifactStore", methods: ["put", "putTree", "get", "text", "list"] },
  { module: "github", name: "GitHubPullRequests", methods: ["validateBinding", "prepare", "execute", "reconcile", "cancel"] },
  { module: "egress/client", name: "EgressClient", methods: ["openSession", "closeSession", "denials", "revoke"] },
];
