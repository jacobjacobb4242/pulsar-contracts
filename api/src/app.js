import express from "express";
import cors from "cors";
import { randomUUID } from "node:crypto";
import { rpcCircuitBreaker } from "./contractClient.js";
import { errorMiddleware } from "./middleware/errors.js";
import { auditLog } from "./middleware/audit.js";
import merchantsRouter from "./routes/merchants.js";
import paymentsRouter from "./routes/payments.js";

export function buildCorsOptions(env = process.env) {
  const nodeEnv = env.NODE_ENV || "development";
  const isProduction = nodeEnv === "production";

  const allowedOrigins = (env.ALLOWED_ORIGINS || "")
    .split(",")
    .map((origin) => origin.trim())
    .filter((origin) => origin.length > 0);

  if (!isProduction) {
    // Development: allow all origins.
    return {
      origin: true,
      credentials: true,
    };
  }

  // Production: default deny. Only allow origins explicitly listed in
  // ALLOWED_ORIGINS. Requests without an Origin header (e.g. same-origin,
  // server-to-server) are permitted since they are not cross-origin.
  return {
    origin(origin, callback) {
      if (!origin) {
        return callback(null, true);
      }
      if (allowedOrigins.includes(origin)) {
        return callback(null, true);
      }
      return callback(null, false);
    },
    credentials: true,
  };
}

export function createApp(env = process.env) {
  const app = express();

  // Attach a request ID to every request for inclusion in error responses.
  app.use((req, res, next) => {
    req.id = req.headers["x-request-id"] || randomUUID();
    res.setHeader("x-request-id", req.id);
    next();
  });

  app.use(cors(buildCorsOptions(env)));
  app.use(express.json({ limit: "64kb" }));

  // Always 200: the API process itself is healthy even when the RPC is not.
  app.get("/health", (_req, res) =>
    res.json({ status: "ok", circuit: { sorobanRpc: rpcCircuitBreaker.state } })
  );

  app.use("/api", auditLog);
  app.use("/api/merchants", merchantsRouter);
  app.use("/api/payments", paymentsRouter);

  // 404 handler for unmatched routes, using the standard error format.
  app.use((_req, _res, next) => {
    const err = new Error("Not Found");
    err.status = 404;
    err.code = "NOT_FOUND";
    next(err);
  });

  // Shared error middleware must be registered last, after all routes.
  app.use(errorMiddleware);

  return app;
}
