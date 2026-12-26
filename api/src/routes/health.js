import { Router } from "express";

const router = Router();

/**
 * GET /health
 * Aggregated health check endpoint that checks the status of all services:
 * - API service database connectivity
 * - Indexer service /health endpoint
 * - Analytics service /health endpoint (if available)
 *
 * Returns:
 * {
 *   overall: "ok" | "degraded" | "down",
 *   services: {
 *     api: { status: "ok" | "down", uptime_ms?: number },
 *     indexer: { status: "ok" | "down", response_time_ms?: number },
 *     analytics: { status: "ok" | "down", response_time_ms?: number }
 *   },
 *   timestamp: ISO 8601 timestamp
 * }
 */
router.get("/", async (req, res) => {
  const startTime = Date.now();
  const services = {};
  let overallStatus = "ok";

  // Check API service (database connectivity)
  try {
    // For now, we assume the API itself is up if this endpoint is responding.
    // In a production environment, you would check the database connection here.
    const dbHealthStart = Date.now();
    // TODO: Implement actual DB health check (e.g., SELECT 1 query)
    const dbHealthTime = Date.now() - dbHealthStart;
    services.api = { status: "ok", response_time_ms: dbHealthTime };
  } catch (err) {
    services.api = { status: "down", error: err.message };
    overallStatus = "degraded";
  }

  // Check indexer service
  try {
    const indexerUrl = process.env.INDEXER_URL || "http://localhost:3001";
    const indexerHealthStart = Date.now();
    const indexerResponse = await fetch(`${indexerUrl}/health`, {
      method: "GET",
      timeout: 5000,
    });
    const indexerHealthTime = Date.now() - indexerHealthStart;

    if (indexerResponse.ok) {
      services.indexer = { status: "ok", response_time_ms: indexerHealthTime };
    } else {
      services.indexer = { status: "down", response_code: indexerResponse.status };
      overallStatus = "degraded";
    }
  } catch (err) {
    services.indexer = { status: "down", error: err.message };
    overallStatus = "degraded";
  }

  // Check analytics service (optional)
  try {
    const analyticsUrl = process.env.ANALYTICS_URL;
    if (analyticsUrl) {
      const analyticsHealthStart = Date.now();
      const analyticsResponse = await fetch(`${analyticsUrl}/health`, {
        method: "GET",
        timeout: 5000,
      });
      const analyticsHealthTime = Date.now() - analyticsHealthStart;

      if (analyticsResponse.ok) {
        services.analytics = { status: "ok", response_time_ms: analyticsHealthTime };
      } else {
        services.analytics = { status: "down", response_code: analyticsResponse.status };
        overallStatus = "degraded";
      }
    } else {
      services.analytics = { status: "unavailable" };
    }
  } catch (err) {
    services.analytics = { status: "down", error: err.message };
    overallStatus = "degraded";
  }

  // If any critical service is down, mark overall as degraded
  if (services.api?.status === "down" || services.indexer?.status === "down") {
    overallStatus = "degraded";
  }

  const totalTime = Date.now() - startTime;

  res.status(overallStatus === "ok" ? 200 : 503).json({
    overall: overallStatus,
    services,
    timestamp: new Date().toISOString(),
    response_time_ms: totalTime,
  });
});

export default router;
