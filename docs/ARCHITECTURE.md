# System Architecture

This document describes the architecture of the Pulsar payment processing system, including all services, their interactions, and data flows.

## Architecture Diagram

```mermaid
graph TB
    subgraph "Stellar Network"
        StellarNode["⛓️ Stellar Network<br/>(Soroban)"]
    end

    subgraph "Smart Contract"
        Contract["📋 Payment Processing<br/>Contract<br/>(Soroban WASM)"]
    end

    subgraph "Frontend & SDK"
        Frontend["🖥️ Frontend<br/>(React)"]
        SDK["📦 TypeScript SDK<br/>(@pulsar-contracts/sdk)"]
    end

    subgraph "API Layer"
        API["🌐 REST API<br/>(Node.js/Express)<br/>/health, /api/payments, etc."]
    end

    subgraph "Indexer & Analytics"
        Indexer["📑 Event Indexer<br/>(Node.js)<br/>Streams & stores events"]
        IndexerDB["🗄️ Events Database<br/>(PostgreSQL)"]
        Analytics["📊 Analytics Service<br/>(Aggregates & reports)"]
    end

    subgraph "Infrastructure"
        RPC["🔗 RPC Node<br/>(Stellar)<br/>getEvents, invokeTx"]
        DB["🗄️ Main Database<br/>(PostgreSQL)"]
    end

    subgraph "Integrations"
        Webhook["🔔 Webhook Service<br/>(Sends notifications)"]
        Monitoring["📈 Monitoring<br/>(Prometheus, Grafana)"]
    end

    %% Stellar Network interactions
    StellarNode -->|Deploy & invoke| Contract
    StellarNode -->|Events emitted| RPC

    %% Frontend/SDK interactions
    Frontend -->|Uses| SDK
    SDK -->|Calls| API
    API -->|Invokes| Contract
    API -->|RPC call| StellarNode

    %% API interactions
    API -->|Query| DB
    API -->|Health checks| Indexer
    API -->|Health checks| Analytics

    %% Indexer interactions
    RPC -->|getEvents| Indexer
    Indexer -->|Store events| IndexerDB
    Indexer -->|Publish events| Webhook
    Indexer -->|Health endpoint| Monitoring

    %% Analytics interactions
    IndexerDB -->|Query events| Analytics
    Analytics -->|Aggregate data| Monitoring
    Analytics -->|Health endpoint| Monitoring

    %% Webhook interactions
    Webhook -->|Send payment events| Monitoring
    Webhook -->|Store state| DB

    %% Data flows
    Contract -->|Emit events| StellarNode
    StellarNode -->|Events| Indexer
    Indexer -->|Store| IndexerDB
    IndexerDB -->|Aggregate| Analytics
