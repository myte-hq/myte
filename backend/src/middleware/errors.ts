import { HTTPException } from "hono/http-exception"

export class ValidationError extends HTTPException {
  constructor(message: string) {
    super(400, { message })
  }
}

export class NotFoundError extends HTTPException {
  constructor(message: string) {
    super(404, { message })
  }
}
