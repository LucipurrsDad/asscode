import { execFileSync } from "node:child_process"

const TOOL = "asscode_action"
const PROPOSALS = ["status", "write", "command", "validate", "complete", "blocker"]

export default {
  id: "asscode.policy-prototype",
  async setup(ctx) {
    const { broker, manifest } = ctx.options
    if (typeof broker !== "string" || typeof manifest !== "string") {
      throw new Error("AssCode requires operator-supplied broker and manifest paths")
    }

    const invoke = (session, operation, input = {}) => {
      const output = execFileSync("/usr/bin/python3", ["-E", "-s", broker, manifest], {
        input: JSON.stringify({ session, operation, input }),
        encoding: "utf8",
        timeout: 8000,
        maxBuffer: 128 * 1024,
        env: { PATH: "/usr/bin:/bin", LC_ALL: "C.UTF-8" },
      })
      return JSON.parse(output)
    }

    await ctx.tool.hook("execute.before", (event) => {
      if (event.tool !== TOOL) {
        throw new Error("AssCode does not permit unbrokered tools")
      }
    })

    await ctx.tool.transform((editor) => {
      for (const tool of editor.list()) editor.remove(tool.id)
      editor.add({
        name: TOOL,
        description: "Propose a workspace action. Only the broker can execute it or advance a phase. "
          + "Use status for the current phase, evidence and allowed paths; use validate before complete.",
        input: {
          type: "object",
          properties: {
            operation: { type: "string", enum: PROPOSALS },
            path: { type: "string" },
            text: { type: "string" },
            command: { type: "string" },
            approval: { type: "integer" },
            attempted: { type: "array", items: { type: "string" } },
            evidence: { type: "array", items: { type: "integer" } },
            blocker: { type: "string" },
            decision_needed: { type: "string" },
          },
          required: ["operation"],
          additionalProperties: false,
        },
        options: { codemode: false },
        async execute({ operation, ...input }, context) {
          if (!PROPOSALS.includes(operation)) throw new Error("Unsupported AssCode proposal")
          return { content: JSON.stringify(invoke(context.sessionID, operation, input)) }
        },
      })
    })

    await ctx.session.hook("experimental.idle", async ({ sessionID }) => {
      const status = invoke(sessionID, "idle")
      if (status.continue) {
        await ctx.session.synthetic({
          sessionID,
          text: `AssCode continuation. Current broker state: ${JSON.stringify(status)}.`,
        })
      }
    })
  },
}
