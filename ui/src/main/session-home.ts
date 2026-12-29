import { type Answer } from './summon-turn'

interface HomeOwner {
  slug: string
  name: string
  home: string
}

export interface SessionHomeServices {
  bots(): Promise<readonly HomeOwner[]>
  ensureBotHome(slug: string): Promise<boolean>
  request(method: string, params: unknown): Promise<unknown>
}

export async function forwardPreparedSession(
  method: string,
  params: unknown,
  services: SessionHomeServices,
): Promise<Answer> {
  if (method === 'session.new' || method === 'session.open') {
    const directory = (params as { directory?: unknown } | null)?.directory
    const owner = (await services.bots()).find((each) => each.home === directory)
    if (owner && !(await services.ensureBotHome(owner.slug))) {
      return { error: { code: 'bad_request', message: `could not make the folder for ${owner.name}` } }
    }
  }
  return { ok: await services.request(method, params) }
}
