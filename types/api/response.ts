export type Success<T = {}> = { ok: true } & T
export type Failure = { ok: false; error: string }
export type ApiResult<T = {}> = Success<T> | Failure

/**
 * Success API response helper.
 */
export function success<T extends {}>(data: T): Success<T> {
  return { ok: true, ...data }
}

/**
 * Failure API response helper.
 */
export function failure(error: string): Failure {
  return { ok: false, error }
}

