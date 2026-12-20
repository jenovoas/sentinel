"""
Sentinel Vault - Database Models
SQLAlchemy models for PostgreSQL
"""
from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
from sqlalchemy import Column, String, Integer, Float, DateTime, JSON, create_engine
from sqlalchemy.ext.declarative import declarative_base
from sqlalchemy.orm import sessionmaker
from datetime import datetime
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from app.redaction import mask_url_credentials

Base = declarative_base()


class Document(Base):
    """Document metadata (encrypted files)"""
    __tablename__ = 'documents'
    
    id = Column(String, primary_key=True)  # UUID
    user_id = Column(String, nullable=False)  # User who owns this document
    filename = Column(String, nullable=False)
    file_path = Column(String, nullable=False)  # Path to encrypted file
    file_hash = Column(String, nullable=False)  # SHA-256 hash
    file_size = Column(Integer, nullable=False)  # Bytes
    category = Column(String, default='general')
    tags = Column(JSON, default=[])  # List of tags
    nonce = Column(String, nullable=False)  # For decryption
    created_at = Column(DateTime, default=datetime.utcnow)
    accessed_at = Column(DateTime, default=datetime.utcnow)


class Wallet(Base):
    """Crypto wallet metadata"""
    __tablename__ = 'wallets'
    
    id = Column(String, primary_key=True)
    user_id = Column(String, nullable=False)
    chain = Column(String, nullable=False)  # bitcoin, ethereum, etc.
    address = Column(String, nullable=False)
    encrypted_seed = Column(String)  # Encrypted seed phrase
    nonce = Column(String)  # For decryption
    created_at = Column(DateTime, default=datetime.utcnow)


class Password(Base):
    """Password vault entries"""
    __tablename__ = 'passwords'
    
    id = Column(String, primary_key=True)
    user_id = Column(String, nullable=False)
    service = Column(String, nullable=False)
    username = Column(String)
    encrypted_password = Column(String, nullable=False)
    nonce = Column(String, nullable=False)
    url = Column(String)
    notes = Column(String)
    category = Column(String, default='general')
    tags = Column(JSON, default=[])
    created_at = Column(DateTime, default=datetime.utcnow)
    updated_at = Column(DateTime, default=datetime.utcnow)


class Note(Base):
    """Encrypted notes (Obsidian-style)"""
    __tablename__ = 'notes'
    
    id = Column(String, primary_key=True)
    user_id = Column(String, nullable=False)
    title = Column(String, nullable=False)
    encrypted_content = Column(String, nullable=False)  # Ciphertext
    nonce = Column(String, nullable=False)  # For decryption
    content_length = Column(Integer, default=0)  # Original length
    links = Column(String, default="[]")  # JSON list of links found
    tags = Column(String, default="[]")   # JSON list of tags found
    created_at = Column(DateTime, default=datetime.utcnow)
    updated_at = Column(DateTime, default=datetime.utcnow, onupdate=datetime.utcnow)
    accessed_at = Column(DateTime, default=datetime.utcnow)


class Asset(Base):
    """Manual Financial Asset (Fiat, Stock, Gold, etc.)"""
    __tablename__ = "assets"

    id = Column(Integer, primary_key=True, index=True)
    user_id = Column(String, index=True)
    name = Column(String)           # e.g. "Cash under mattress", "AAPL Stock"
    category = Column(String)       # fiat, stock, real_estate, crypto_manual, gold
    amount = Column(Float)          # quantity
    value_usd = Column(Float)       # total value in USD (manual entry for now)
    currency = Column(String, default="USD")
    updated_at = Column(DateTime, default=datetime.utcnow, onupdate=datetime.utcnow)


# Database setup
DATABASE_URL = os.getenv('DATABASE_URL', 'sqlite:///./sentinel_vault.db')
engine = create_engine(DATABASE_URL)
SessionLocal = sessionmaker(autocommit=False, autoflush=False, bind=engine)


def init_db():
    """Initialize database (create tables)"""
    Base.metadata.create_all(bind=engine)
    print("✅ Database initialized")


def get_db():
    """Get database session"""
    db = SessionLocal()
    try:
        yield db
    finally:
        db.close()


def print_database_url():
    """Print the configured database URL with any credentials masked."""
    print(f"   URL: {mask_url_credentials(DATABASE_URL)}")


if __name__ == "__main__":
    print("🗄️  Initializing Sentinel Vault Database\n")
    init_db()
    
    # Test connection
    db = SessionLocal()
    print(f"✅ Database connection successful")
    print_database_url()
    print(f"   Tables: {Base.metadata.tables.keys()}")
    db.close()
