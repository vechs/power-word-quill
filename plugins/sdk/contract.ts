/** Service v1 JSON shapes. The HTTP adapter must validate untrusted input at runtime. */
export type Health = { status: "ok"; api: 1 };
export type TransformRequest = { input: string };
export type TransformResponse = { output: string };
export type UUID = string;
export type PWQEvent = { id: UUID } & (
    | { type: "account.created.v1"; data: { account: UUID } }
    | { type: "campaign.created.v1"; data: { workspace: UUID; campaign: UUID } }
    | { type: "session.published.v1"; data: { workspace: UUID; campaign: UUID; session: UUID } }
);

/** Example handler after authentication and byte limits. */
export function transform({ input }: TransformRequest): TransformResponse {
    return { output: input.trim() };
}
