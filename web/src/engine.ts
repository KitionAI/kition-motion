import type { KitModuleManifest } from '@kition/base/editor'

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
export const COMMENT_COMMANDS = ['comment.add', 'comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'] as const

/** Comment commands on a thread: they hold `thread:<id>` (taken with the `comment` permission); a new thread takes none. */
const THREAD_COMMANDS = new Set<string>(['comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'])

/** Whether `command` is one of the comment commands (they never take the project's leases). */
export function isCommentCommand(command: string): boolean {
  return command === 'comment.list' || (COMMENT_COMMANDS as readonly string[]).includes(command)
}

type ListedThreads = { threads?: { id: string; comments?: { id: string }[] }[] }

/**
 * The lease a comment command takes, its thread's id (`thread:<id>`, as `comment.list` gives it): the thread it names,
 * or the one that holds the comment it names (`comment:<id>`), looked up in `list`. Null for a new thread, a list and a
 * command that is no comment's; a comment no thread holds is refused, for nothing of it can be held.
 */
export async function threadScope(command: string, params: Record<string, unknown> | undefined, list: () => Promise<ListedThreads | null>): Promise<string | null> {
  const id = params?.id
  if (!THREAD_COMMANDS.has(command) || typeof id !== 'string') return null
  if (id.startsWith('thread:')) return id
  const thread = (await list())?.threads?.find((thread) => thread.comments?.some((comment) => comment.id === id))
  if (!thread) throw new Error(`not-found: there is no comment ${id}`)
  return thread.id
}

/** The engine, from this package's own folder. Its fonts are files the kit brings (`resources.lock.json`), each read once a project's text needs it. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.motion',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_motion_kit',
    documentClass: 'MotionDocument',
    commentCommands: COMMENT_COMMANDS,
    // They are kition-sdk's shared ones: the editor names a comment by its own `comment:…` id.
    sharedComments: true,
  }
}
