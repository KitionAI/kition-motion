import type { KitModuleManifest } from '@kition/sdk/editor'

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
export const COMMENT_COMMANDS = ['comment.add', 'comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'] as const

/** Comment commands on a thread: they hold `thread:<id>` (taken with the `comment` permission); a new thread takes none. */
const THREAD_COMMANDS = new Set<string>(['comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'])

/** Whether `command` is one of the comment commands (they never take the project's leases). */
export function isCommentCommand(command: string): boolean {
  return command === 'comment.list' || (COMMENT_COMMANDS as readonly string[]).includes(command)
}

/** The lease a comment command takes, the thread's id (`thread:<id>`, as comment.list gives it), or null (a new thread, a list, a command that is no comment's). */
export function threadScope(command: string, params: Record<string, unknown> | undefined): string | null {
  return THREAD_COMMANDS.has(command) && typeof params?.id === 'string' ? params.id : null
}

/** The engine, from this package's own folder. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.motion',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_motion_kit',
    documentClass: 'MotionDocument',
    commentCommands: COMMENT_COMMANDS,
    // The engine has no font of its own: it asks for the files a project's text is drawn with
    // (build-engine.sh puts all of them here), so a project in English loads no Chinese font.
    packageFonts: new URL('./fonts/', document.baseURI).href,
  }
}
