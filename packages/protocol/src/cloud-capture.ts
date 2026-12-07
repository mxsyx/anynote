import { z } from "zod";

const uuid = z.string().uuid(),
  hash = z.string().regex(/^[a-f0-9]{64}$/);
export const captureTargetSchema = z
  .object({
    notebookId: uuid,
    lineageId: uuid,
    parentId: uuid.nullable(),
    observedGenerationId: uuid,
  })
  .strict();
export type CaptureTarget = z.infer<typeof captureTargetSchema>;
export const libraryNodeSchema = z
  .object({
    id: uuid,
    parentId: uuid.nullable(),
    kind: z.enum(["folder", "note"]),
    title: z.string().max(240),
    noteType: z.enum(["markdown", "pdf", "image"]).nullable(),
  })
  .strict();
export const libraryResourceSchema = z
  .object({
    id: uuid,
    hash,
    size: z.number().int().nonnegative().safe(),
    mime: z.string(),
    name: z.string(),
  })
  .strict();
export const libraryNoteSchema = z
  .object({
    id: uuid,
    title: z.string().max(240),
    noteType: z.enum(["markdown", "pdf", "image"]),
    revisionId: uuid.nullable(),
    body: z.string(),
    primaryResourceId: uuid.nullable(),
    resources: z.array(libraryResourceSchema),
  })
  .strict();
