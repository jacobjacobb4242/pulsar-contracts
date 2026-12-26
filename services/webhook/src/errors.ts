import type { NextFunction, Request, Response } from "express";

export class ApiError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

export function notFoundHandler(_req: Request, _res: Response, next: NextFunction): void {
  next(new ApiError("NOT_FOUND", "Route not found", 404));
}

export function errorHandler(
  err: Error & { status?: number; code?: string },
  _req: Request,
  res: Response,
  _next: NextFunction,
): void {
  const status = err.status ?? 500;
  if (status >= 500) console.error("[api]", err);
  res.status(status).json({
    error: {
      code: err.code ?? (status < 500 ? "BAD_REQUEST" : "INTERNAL_ERROR"),
      message: status === 500 ? "Internal server error" : err.message,
      requestId: res.locals.requestId,
    },
  });
}
