#!/bin/bash
set -e

echo "⏳ Waiting for PostgreSQL (postgres:5432) to be ready..."
while ! nc -z postgres 5432; do
  sleep 1
done

echo "✅ PostgreSQL is ready!"
echo "🔄 Running Alembic migrations..."

python -m alembic upgrade head
unset MIGRATION_DATABASE_URL

echo "🗄️ Ensuring all model tables exist..."
python -c "import asyncio; import app.models; from app.database import init_db; asyncio.run(init_db())"

echo "🔐 Initializing missing Cortex security patterns..."
python -m app.init_cortex

echo "🚀 Starting Sentinel Backend..."
exec uvicorn app.main:app --host 0.0.0.0 --port 8000
