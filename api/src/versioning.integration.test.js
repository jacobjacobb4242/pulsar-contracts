'use strict';

const request = require('supertest');
const app = require('../app');

describe('API versioning integration', () => {
  describe('versioned routes', () => {
    it('responds on GET /api/v1/merchants', async () => {
      const res = await request(app).get('/api/v1/merchants');

      expect(res.status).toBe(200);
      expect(res.body).toBeDefined();
    });

    it('responds on GET /api/v1/payments', async () => {
      const res = await request(app).get('/api/v1/payments');

      expect(res.status).toBe(200);
      expect(res.body).toBeDefined();
    });

    it('responds on GET /api/v1/merchants/:id', async () => {
      const res = await request(app).get('/api/v1/merchants/1');

      expect([200, 404]).toContain(res.status);
    });

    it('responds on GET /api/v1/payments/:id', async () => {
      const res = await request(app).get('/api/v1/payments/1');

      expect([200, 404]).toContain(res.status);
    });
  });

  describe('GET /api meta endpoint', () => {
    it('returns the list of supported versions with deprecation dates', async () => {
      const res = await request(app).get('/api');

      expect(res.status).toBe(200);
      expect(res.body).toBeDefined();
      expect(Array.isArray(res.body.versions)).toBe(true);
      expect(res.body.versions.length).toBeGreaterThan(0);

      const v1 = res.body.versions.find((v) => v.version === 'v1');
      expect(v1).toBeDefined();
      expect(v1).toHaveProperty('deprecationDate');
      expect(v1).toHaveProperty('status');
    });

    it('includes v1 as a supported version', async () => {
      const res = await request(app).get('/api');

      expect(res.status).toBe(200);
      const versions = res.body.versions.map((v) => v.version);
      expect(versions).toContain('v1');
    });

    it('reports a deprecation date for each supported version', async () => {
      const res = await request(app).get('/api');

      expect(res.status).toBe(200);
      for (const version of res.body.versions) {
        expect(version).toHaveProperty('deprecationDate');
        expect(version.deprecationDate).not.toBeUndefined();
      }
    });
  });

  describe('unversioned routes', () => {
    it('does not serve GET /api/payments (404 or redirect)', async () => {
      const res = await request(app).get('/api/payments');

      expect([301, 302, 307, 308, 404]).toContain(res.status);
    });

    it('does not serve GET /api/merchants (404 or redirect)', async () => {
      const res = await request(app).get('/api/merchants');

      expect([301, 302, 307, 308, 404]).toContain(res.status);
    });

    it('redirects unversioned requests to the current version when redirect is enabled', async () => {
      const res = await request(app).get('/api/payments');

      if ([301, 302, 307, 308].includes(res.status)) {
        expect(res.headers.location).toMatch(/\/api\/v\d+\/payments$/);
      } else {
        expect(res.status).toBe(404);
      }
    });
  });
});