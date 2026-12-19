"""Force tenant isolation for authenticated runtime queries."""

from alembic import op
from app import models  # noqa: F401 -- ensure model metadata is complete
from app.database import Base


revision = "20261219_tenant_rls"
down_revision = "20261030_directory_identity_auth"
branch_labels = None
depends_on = None


TENANT_TABLES = ("users", "audit_logs", "incidents")
CHILD_TABLES = ("incident_audit_logs", "incident_attachments")


def upgrade() -> None:
    # The prior startup path used create_all after migrations; preserve that
    # behavior while running DDL under the migration owner, never the API role.
    Base.metadata.create_all(bind=op.get_bind(), checkfirst=True)

    op.execute("DROP POLICY IF EXISTS rls_users_tenant ON public.users")
    op.execute("DROP POLICY IF EXISTS rls_audit_logs_tenant ON public.audit_logs")
    for table in TENANT_TABLES:
        op.execute(f"DROP POLICY IF EXISTS {table}_tenant_isolation ON public.{table}")
        op.execute(
            f"CREATE POLICY {table}_tenant_isolation ON public.{table} "
            "USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid) "
            "WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)"
        )
        op.execute(f"ALTER TABLE public.{table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE public.{table} FORCE ROW LEVEL SECURITY")

    for table in CHILD_TABLES:
        op.execute(f"DROP POLICY IF EXISTS {table}_tenant_isolation ON public.{table}")
        op.execute(
            f"CREATE POLICY {table}_tenant_isolation ON public.{table} "
            f"USING (EXISTS (SELECT 1 FROM public.incidents i "
            f"WHERE i.id = public.{table}.incident_id)) "
            f"WITH CHECK (EXISTS (SELECT 1 FROM public.incidents i "
            f"WHERE i.id = public.{table}.incident_id))"
        )
        op.execute(f"ALTER TABLE public.{table} ENABLE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE public.{table} FORCE ROW LEVEL SECURITY")

    op.execute("GRANT USAGE ON SCHEMA public TO sentinel_app")
    op.execute(
        "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO sentinel_app"
    )
    op.execute("GRANT USAGE, SELECT, UPDATE ON ALL SEQUENCES IN SCHEMA public TO sentinel_app")
    op.execute(
        "ALTER DEFAULT PRIVILEGES IN SCHEMA public "
        "GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO sentinel_app"
    )
    op.execute(
        "ALTER DEFAULT PRIVILEGES IN SCHEMA public "
        "GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO sentinel_app"
    )


def downgrade() -> None:
    for table in CHILD_TABLES + ("incidents",):
        op.execute(f"DROP POLICY IF EXISTS {table}_tenant_isolation ON public.{table}")
        op.execute(f"ALTER TABLE public.{table} NO FORCE ROW LEVEL SECURITY")
        op.execute(f"ALTER TABLE public.{table} DISABLE ROW LEVEL SECURITY")

    for table, policy in (
        ("users", "rls_users_tenant"),
        ("audit_logs", "rls_audit_logs_tenant"),
    ):
        op.execute(f"DROP POLICY IF EXISTS {table}_tenant_isolation ON public.{table}")
        op.execute(
            f"CREATE POLICY {policy} ON public.{table} "
            "USING (tenant_id = current_setting('app.current_tenant_id')::uuid)"
        )
        op.execute(f"ALTER TABLE public.{table} NO FORCE ROW LEVEL SECURITY")
