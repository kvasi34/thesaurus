use std::collections::HashSet;

use thesaurus::{
    aof::{AofWriter, AppendFSyncMode},
    executor::Executor,
    handler::Handler,
    resp2,
    resp2::RespValue,
    store::Store,
};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use xxhash_rust::xxh3::xxh3_64;

async fn start_handler() -> std::net::SocketAddr {
    start_handler_with_store(Store::new()).await
}

async fn start_handler_with_store(store: Store) -> std::net::SocketAddr {
    start_handler_with_store_and_lazyfree(store, false).await
}

async fn start_handler_with_store_and_lazyfree(
    store: Store,
    lazyfree_lazy_user_flush: bool,
) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        Handler::new(socket, Executor::new(store, lazyfree_lazy_user_flush), None)
            .run_handler()
            .await
            .unwrap();
    });
    addr
}

#[tokio::test]
async fn test_ping_no_message() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nPING\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("PONG".to_string()));
}

#[tokio::test]
async fn test_ping_with_message() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$4\r\nPING\r\n$5\r\nhello\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("hello".to_string())));
}

#[tokio::test]
async fn test_set() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_get_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

#[tokio::test]
async fn test_get_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_del_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nDEL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_del_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$3\r\nDEL\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_del_multiple_keys() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nbaz\r\n$3\r\nqux\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DEL two existing keys and one missing key — expect count 2
    client
        .write_all(b"*4\r\n$3\r\nDEL\r\n$3\r\nfoo\r\n$3\r\nbaz\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_getdel_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$6\r\nGETDEL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

#[tokio::test]
async fn test_getdel_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nGETDEL\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_getdel_removes_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$6\r\nGETDEL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_getdel_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nGETDEL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_mget_single_key() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MGET foo
    client
        .write_all(b"*2\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![RespValue::BulkString(Some("bar".to_string()))]))
    );
}

#[tokio::test]
async fn test_mget_returns_values_in_requested_order() {
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MGET baz foo
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nbaz\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("qux".to_string())),
            RespValue::BulkString(Some("bar".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_mget_missing_key_returns_null_element() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MGET foo missing
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("bar".to_string())),
            RespValue::BulkString(None),
        ]))
    );
}

#[tokio::test]
async fn test_mget_non_string_key_returns_null_element() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();
    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // MGET never fails on wrong type — the list key yields a null element
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("bar".to_string())),
            RespValue::BulkString(None),
        ]))
    );
}

#[tokio::test]
async fn test_mget_expired_key_returns_null_element() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MGET foo baz
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n$3\r\nbaz\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(None),
            RespValue::BulkString(Some("qux".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_mget_duplicate_keys() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MGET foo foo
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("bar".to_string())),
            RespValue::BulkString(Some("bar".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_mget_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nMGET\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_mset_single_pair() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo bar
    client
        .write_all(b"*3\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // GET foo
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

#[tokio::test]
async fn test_mset_multiple_pairs() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo bar baz qux
    client
        .write_all(b"*5\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n$3\r\nbaz\r\n$3\r\nqux\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // MGET foo baz
    client
        .write_all(b"*3\r\n$4\r\nMGET\r\n$3\r\nfoo\r\n$3\r\nbaz\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("bar".to_string())),
            RespValue::BulkString(Some("qux".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_mset_overwrites_existing_key() {
    let store = Store::new();
    store.set_string("foo", "old");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo new
    client
        .write_all(b"*3\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$3\r\nnew\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // GET foo
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("new".to_string())));
}

#[tokio::test]
async fn test_mset_overwrites_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // MSET never fails on wrong type — the list is replaced by a string
    client
        .write_all(b"*3\r\n$4\r\nMSET\r\n$6\r\nmylist\r\n$1\r\nx\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // GET mylist
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("x".to_string())));
}

#[tokio::test]
async fn test_mset_clears_existing_ttl() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() + Duration::from_secs(60));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo new
    client
        .write_all(b"*3\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$3\r\nnew\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // TTL foo — -1 means the key exists without an expiry
    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_mset_duplicate_keys_last_value_wins() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo 1 foo 2
    client
        .write_all(b"*5\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$1\r\n1\r\n$3\r\nfoo\r\n$1\r\n2\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // GET foo
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("2".to_string())));
}

#[tokio::test]
async fn test_mset_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nMSET\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_mset_trailing_key_without_value() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // MSET foo bar baz — the last key has no value to pair with
    client
        .write_all(b"*4\r\n$4\r\nMSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n$3\r\nbaz\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));

    // Nothing was written — the command failed before reaching the store
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_strlen_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // STRLEN foo
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_strlen_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // STRLEN missing
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_strlen_empty_string() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo ""
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$0\r\n\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // STRLEN foo
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_strlen_counts_bytes_not_characters() {
    let store = Store::new();
    // "héllo" is 5 characters but 6 bytes: 'é' is two bytes in UTF-8
    store.set_string("foo", "héllo");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // STRLEN foo
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(6));
}

#[tokio::test]
async fn test_strlen_reflects_updated_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo longer
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$6\r\nlonger\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // STRLEN foo
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(6));
}

#[tokio::test]
async fn test_strlen_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // STRLEN foo — an expired key is treated as missing
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_strlen_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // STRLEN mylist
    client
        .write_all(b"*2\r\n$6\r\nSTRLEN\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_strlen_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$6\r\nSTRLEN\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_incr_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCR counter — a missing key is treated as 0
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_incr_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo 10
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$2\r\n10\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCR foo
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(11));

    // GET foo — the new value is stored as a string
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("11".to_string())));
}

#[tokio::test]
async fn test_incr_repeated_calls_accumulate() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    for expected in 1..=3 {
        // INCR counter
        client
            .write_all(b"*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n")
            .await
            .unwrap();
        let response = resp2::decode_async(&mut client).await.unwrap();
        assert_eq!(response, RespValue::Integer(expected));
    }
}

#[tokio::test]
async fn test_incr_non_integer_value() {
    let store = Store::new();
    store.set_string("foo", "hello");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCR foo
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_incr_overflow() {
    let store = Store::new();
    store.set_string("foo", "9223372036854775807");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCR foo — i64::MAX + 1 overflows
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
    );
}

#[tokio::test]
async fn test_incr_preserves_ttl() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "10");
    store.set_ttl("foo", Instant::now() + Duration::from_secs(60));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCR foo
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(11));

    // TTL foo — the expiry set before INCR must still be there
    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(
        matches!(response, RespValue::Integer(t) if t > 0),
        "expected a positive TTL, got {:?}",
        response
    );
}

#[tokio::test]
async fn test_incr_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "10");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCR foo — an expired key is treated as missing
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_incr_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCR mylist
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_incr_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nINCR\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_decr_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECR counter — a missing key is treated as 0
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$7\r\ncounter\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_decr_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo 10
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$2\r\n10\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECR foo
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(9));

    // GET foo — the new value is stored as a string
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("9".to_string())));
}

#[tokio::test]
async fn test_decr_repeated_calls_accumulate() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    for expected in 1..=3 {
        // DECR counter
        client
            .write_all(b"*2\r\n$4\r\nDECR\r\n$7\r\ncounter\r\n")
            .await
            .unwrap();
        let response = resp2::decode_async(&mut client).await.unwrap();
        assert_eq!(response, RespValue::Integer(-expected));
    }
}

#[tokio::test]
async fn test_decr_non_integer_value() {
    let store = Store::new();
    store.set_string("foo", "hello");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECR foo
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_decr_overflow() {
    let store = Store::new();
    store.set_string("foo", "-9223372036854775808");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECR foo — i64::MIN - 1 overflows
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
    );
}

#[tokio::test]
async fn test_decr_preserves_ttl() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "10");
    store.set_ttl("foo", Instant::now() + Duration::from_secs(60));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECR foo
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(9));

    // TTL foo — the expiry set before DECR must still be there
    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(
        matches!(response, RespValue::Integer(t) if t > 0),
        "expected a positive TTL, got {:?}",
        response
    );
}

#[tokio::test]
async fn test_decr_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "10");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECR foo — an expired key is treated as missing
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_decr_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECR mylist
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_decr_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nDECR\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_incrby_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo 10
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$2\r\n10\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCRBY foo 5
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n$1\r\n5\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(15));

    // GET foo — the new value is stored as a string
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("15".to_string())));
}

#[tokio::test]
async fn test_incrby_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCRBY counter 5 — a missing key is treated as 0
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$7\r\ncounter\r\n$1\r\n5\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(5));
}

#[tokio::test]
async fn test_incrby_negative_increment() {
    let store = Store::new();
    store.set_string("foo", "10");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCRBY foo -3
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n$2\r\n-3\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(7));
}

#[tokio::test]
async fn test_incrby_invalid_increment() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCRBY foo abc
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n$3\r\nabc\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_incrby_invalid_increment_checked_before_key_type() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCRBY mylist abc — like Redis, the argument is rejected before the key type is checked
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$6\r\nmylist\r\n$3\r\nabc\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_incrby_non_integer_value() {
    let store = Store::new();
    store.set_string("foo", "hello");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCRBY foo 5
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n$1\r\n5\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_incrby_overflow() {
    let store = Store::new();
    store.set_string("foo", "9223372036854775807");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // INCRBY foo 1 — i64::MAX + 1 overflows
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
    );
}

#[tokio::test]
async fn test_incrby_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCRBY mylist 5
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$6\r\nmylist\r\n$1\r\n5\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_incrby_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nINCRBY\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_decrby_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET foo 10
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$2\r\n10\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECRBY foo 3
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$3\r\nfoo\r\n$1\r\n3\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(7));

    // GET foo — the new value is stored as a string
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("7".to_string())));
}

#[tokio::test]
async fn test_decrby_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECRBY counter 3 — a missing key is treated as 0
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$7\r\ncounter\r\n$1\r\n3\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-3));
}

#[tokio::test]
async fn test_decrby_min_value_decrement() {
    let store = Store::new();
    store.set_string("foo", "10");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECRBY foo -9223372036854775808 — negating i64::MIN overflows
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$3\r\nfoo\r\n$20\r\n-9223372036854775808\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR decrement would overflow".to_string())
    );

    // GET foo — the value is left unchanged
    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("10".to_string())));
}

#[tokio::test]
async fn test_decrby_overflow() {
    let store = Store::new();
    store.set_string("foo", "-2");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECRBY foo 9223372036854775807 — -2 - i64::MAX overflows
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$3\r\nfoo\r\n$19\r\n9223372036854775807\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
    );
}

#[tokio::test]
async fn test_decrby_invalid_decrement() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DECRBY foo abc
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$3\r\nfoo\r\n$3\r\nabc\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
    );
}

#[tokio::test]
async fn test_decrby_non_string_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$5\r\nRPUSH\r\n$6\r\nmylist\r\n$1\r\na\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECRBY mylist 3
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$6\r\nmylist\r\n$1\r\n3\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_decrby_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nDECRBY\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_exists_existing_key() {
    let store = Store::new();
    store.set_string("key1", "Hello");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nEXISTS\r\n$4\r\nkey1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_exists_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nEXISTS\r\n$9\r\nnosuchkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_exists_multiple_key() {
    let store = Store::new();
    store.set_string("key1", "Hello");
    store.set_string("key2", "World");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // EXISTS key1 key2 nosuchkey — expect 2
    client
        .write_all(b"*4\r\n$6\r\nEXISTS\r\n$4\r\nkey1\r\n$4\r\nkey2\r\n$9\r\nnosuchkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_ttl_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_pttl_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_ttl_key_without_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_pttl_key_without_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_persist_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$7\r\nPERSIST\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_persist_key_without_ttl() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$7\r\nPERSIST\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_expire_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$2\r\n60\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_expire_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$7\r\nmissing\r\n$2\r\n60\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_ttl_key_with_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$2\r\n60\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pttl_key_with_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$2\r\n60\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(ms) => assert!(ms > 0 && ms <= 60_000),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_ttl_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_pttl_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_persist_key_with_ttl() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$2\r\n60\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$7\r\nPERSIST\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

/// Builds an EXPIREAT command for `key` with a deadline `offset_secs` seconds from now.
fn expireat_cmd(key: &str, offset_secs: i64) -> Vec<u8> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let deadline = (now_secs + offset_secs).to_string();
    resp2::encode(&RespValue::Array(Some(vec![
        RespValue::BulkString(Some("EXPIREAT".to_string())),
        RespValue::BulkString(Some(key.to_string())),
        RespValue::BulkString(Some(deadline)),
    ])))
}

/// Builds a PEXPIREAT command for `key` with a deadline `offset_ms` milliseconds from now.
fn pexpireat_cmd(key: &str, offset_ms: i64) -> Vec<u8> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let deadline = (now_ms + offset_ms).to_string();
    resp2::encode(&RespValue::Array(Some(vec![
        RespValue::BulkString(Some("PEXPIREAT".to_string())),
        RespValue::BulkString(Some(key.to_string())),
        RespValue::BulkString(Some(deadline)),
    ])))
}

#[tokio::test]
async fn test_pexpireat_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pexpireat_cmd("foo", 60_000))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_pexpireat_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pexpireat_cmd("missing", 60_000))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_pexpireat_deadline_in_past() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // Use a hardcoded timestamp from the past (1 second after the Unix epoch)
    client
        .write_all(b"*3\r\n$9\r\nPEXPIREAT\r\n$3\r\nfoo\r\n$4\r\n1000\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_pexpireat_deadline_in_past_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Deadline 60 seconds in the past — should return 0, not 1
    client
        .write_all(&pexpireat_cmd("foo", -60_000))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_ttl_after_pexpireat() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Set TTL to 60 seconds from now via PEXPIREAT
    client
        .write_all(&pexpireat_cmd("foo", 60_000))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pttl_after_pexpireat() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Set TTL to 60 seconds from now via PEXPIREAT
    client
        .write_all(&pexpireat_cmd("foo", 60_000))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(ms) => assert!(ms > 0 && ms <= 60_000),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pexpire_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$7\r\nPEXPIRE\r\n$3\r\nfoo\r\n$5\r\n60000\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_pexpire_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$7\r\nPEXPIRE\r\n$7\r\nmissing\r\n$5\r\n60000\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_ttl_after_pexpire() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$7\r\nPEXPIRE\r\n$3\r\nfoo\r\n$5\r\n60000\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pttl_after_pexpire() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$7\r\nPEXPIRE\r\n$3\r\nfoo\r\n$5\r\n60000\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(ms) => assert!(ms > 0 && ms <= 60_000),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_expireat_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(&expireat_cmd("foo", 60)).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_expireat_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&expireat_cmd("missing", 60))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_expireat_deadline_in_past() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // Use a hardcoded timestamp from the past (1 second after the Unix epoch)
    client
        .write_all(b"*3\r\n$8\r\nEXPIREAT\r\n$3\r\nfoo\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_expireat_deadline_in_past_existing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Deadline 60 seconds in the past — should return 0, not 1
    client.write_all(&expireat_cmd("foo", -60)).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_ttl_after_expireat() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(&expireat_cmd("foo", 60)).await.unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pttl_after_expireat() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(&expireat_cmd("foo", 60)).await.unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nPTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(ms) => assert!(ms > 0 && ms <= 60_000),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_expiretime_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("EXPIRETIME".to_string())),
            RespValue::BulkString(Some("missing".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_expiretime_key_without_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("EXPIRETIME".to_string())),
            RespValue::BulkString(Some("foo".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_expiretime_key_with_expiry() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$4\r\n3600\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("EXPIRETIME".to_string())),
            RespValue::BulkString(Some("foo".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let expected = now_secs + 3600;
    match response {
        RespValue::Integer(ts) => {
            assert!((ts - expected).abs() < 5, "expected ~{expected}, got {ts}")
        }
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_pexpiretime_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("PEXPIRETIME".to_string())),
            RespValue::BulkString(Some("missing".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-2));
}

#[tokio::test]
async fn test_pexpiretime_key_without_expiry() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("PEXPIRETIME".to_string())),
            RespValue::BulkString(Some("foo".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

#[tokio::test]
async fn test_pexpiretime_key_with_expiry() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$4\r\n3600\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&resp2::encode(&RespValue::Array(Some(vec![
            RespValue::BulkString(Some("PEXPIRETIME".to_string())),
            RespValue::BulkString(Some("foo".to_string())),
        ]))))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let expected = now_ms + 3600 * 1000;
    match response {
        RespValue::Integer(ts) => assert!(
            (ts - expected).abs() < 5000,
            "expected ~{expected}, got {ts}"
        ),
        _ => panic!("expected integer response"),
    }
}

#[tokio::test]
async fn test_digest() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nDIGEST\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::BulkString(Some(format!("{:016x}", xxh3_64(b"bar"))))
    );
}

#[tokio::test]
async fn test_digest_null() {
    let addr = start_handler_with_store(Store::new()).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nDIGEST\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_select_ok() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nSELECT\r\n$1\r\n0\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_select_out_of_index() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nSELECT\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError("ERR DB index is out of range".to_string())
    );
}

#[tokio::test]
async fn test_dbsize() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$6\r\nDBSIZE\r\n").await.unwrap();
    let mut response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$4\r\nkey1\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$4\r\nkey2\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$4\r\nkey3\r\n$3\r\nbaz\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(b"*1\r\n$6\r\nDBSIZE\r\n").await.unwrap();
    response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_flushdb() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_ttl("foo", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store.clone()).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$7\r\nFLUSHDB\r\n").await.unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
    assert_eq!(store.size(), 0);
}

#[tokio::test]
async fn test_flushdb_sync() {
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");

    let addr = start_handler_with_store(store.clone()).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$7\r\nFLUSHDB\r\n$4\r\nSYNC\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
    assert_eq!(store.size(), 0);
}

#[tokio::test]
async fn test_flushdb_async() {
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");

    let addr = start_handler_with_store(store.clone()).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$7\r\nFLUSHDB\r\n$5\r\nASYNC\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
    assert_eq!(store.size(), 0);
}

#[tokio::test]
async fn test_flushdb_default_is_sync_when_lazyfree_off() {
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");

    let addr = start_handler_with_store_and_lazyfree(store.clone(), false).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$7\r\nFLUSHDB\r\n").await.unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
    assert_eq!(store.size(), 0);
}

#[tokio::test]
async fn test_flushdb_default_is_async_when_lazyfree_on() {
    let store = Store::new();
    store.set_string("foo", "bar");
    store.set_string("baz", "qux");

    let addr = start_handler_with_store_and_lazyfree(store.clone(), true).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$7\r\nFLUSHDB\r\n").await.unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // OK guarantees the swap is done. Insert into the new (empty) data structure
    // while the background drop task may still be pending.
    store.set_string("new_key", "value");

    // Yield to give the background drop task a chance to run — it holds only
    // the old data and must not affect new_key.
    tokio::task::yield_now().await;

    assert_eq!(store.get_string("new_key"), Ok(Some("value".to_string())));
    assert_eq!(store.get_string("foo"), Ok(None));
    assert_eq!(store.get_string("baz"), Ok(None));
}

#[tokio::test]
async fn test_expire_written_as_pexpireat_to_aof() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();

    let handle = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        Handler::new(socket, Executor::new(Store::new(), false), Some(aof_writer))
            .run_handler()
            .await
            .unwrap();
    });

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$3\r\nfoo\r\n$4\r\n3600\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Close the connection so the handler reaches EOF and exits cleanly
    drop(client);
    handle.await.unwrap();

    let aof_contents = std::fs::read_to_string(&aof_path).unwrap();

    // The AOF must store PEXPIREAT with an absolute deadline, not the raw EXPIRE
    assert!(
        aof_contents.contains("PEXPIREAT"),
        "AOF should contain PEXPIREAT"
    );
    assert!(
        !aof_contents.contains("EXPIRE\r\n"),
        "AOF should not contain raw EXPIRE"
    );

    // The deadline should be approximately now + 3600s (in ms)
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let expected_deadline_ms = now_ms + 3600 * 1000;
    // Extract the deadline from the AOF by finding the PEXPIREAT command's third bulk string
    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    resp2::decode(&mut reader).unwrap(); // consume the SET command
    let pexpireat = resp2::decode(&mut reader).unwrap();
    if let RespValue::Array(Some(args)) = pexpireat {
        if let RespValue::BulkString(Some(deadline_str)) = &args[2] {
            let deadline_ms: u64 = deadline_str.parse().unwrap();
            let delta = deadline_ms.abs_diff(expected_deadline_ms);
            assert!(
                delta < 5_000,
                "PEXPIREAT deadline should be within 5s of expected: got {deadline_ms}, expected ~{expected_deadline_ms}"
            );
        } else {
            panic!("expected bulk string deadline");
        }
    } else {
        panic!("expected PEXPIREAT array");
    }
}

/// Helper function
/// Creates a TCP listener and a spawns a Handler task with an empty [`thesaurus::store::Store`] instance.
/// Returns the socket address and the Handler task's [`tokio::task::JoinHandle`].
async fn start_handler_with_aof(
    aof_writer: AofWriter,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        Handler::new(socket, Executor::new(Store::new(), false), Some(aof_writer))
            .run_handler()
            .await
            .unwrap();
    });
    (addr, handle)
}

#[tokio::test]
async fn test_noop_write_cmd_not_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // DEL on a missing key returns Integer(0) — should not be written to the AOF
    client
        .write_all(b"*2\r\n$3\r\nDEL\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    // EXPIRE on a missing key also returns Integer(0) — also should not be written
    client
        .write_all(b"*3\r\n$6\r\nEXPIRE\r\n$7\r\nmissing\r\n$2\r\n60\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    drop(client);
    handle.await.unwrap();

    assert_eq!(
        std::fs::read(&aof_path).unwrap(),
        b"",
        "AOF should be empty — no-op commands must not be persisted"
    );
}

#[tokio::test]
async fn test_successful_write_cmd_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // SET returns SimpleString("OK") — must be written to AOF
    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DEL on an existing key returns Integer(1) — must be written to AOF
    client
        .write_all(b"*2\r\n$3\r\nDEL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain SET");
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain DEL");
}

#[tokio::test]
async fn test_incr_returning_zero_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$7\r\ncounter\r\n$2\r\n-1\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCR from -1 returns Integer(0) — a real change, so it must be written to the AOF
    client
        .write_all(b"*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain SET");
    assert_eq!(
        resp2::decode(&mut reader).unwrap(),
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("INCR".to_string())),
            RespValue::BulkString(Some("counter".to_string())),
        ])),
        "AOF should contain INCR"
    );
}

#[tokio::test]
async fn test_decr_returning_zero_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$7\r\ncounter\r\n$1\r\n1\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECR from 1 returns Integer(0) — a real change, so it must be written to the AOF
    client
        .write_all(b"*2\r\n$4\r\nDECR\r\n$7\r\ncounter\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain SET");
    assert_eq!(
        resp2::decode(&mut reader).unwrap(),
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("DECR".to_string())),
            RespValue::BulkString(Some("counter".to_string())),
        ])),
        "AOF should contain DECR"
    );
}

#[tokio::test]
async fn test_incrby_returning_zero_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$7\r\ncounter\r\n$1\r\n5\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // INCRBY by -5 from 5 returns Integer(0) — a real change, so it must be written to the AOF
    client
        .write_all(b"*3\r\n$6\r\nINCRBY\r\n$7\r\ncounter\r\n$2\r\n-5\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain SET");
    assert_eq!(
        resp2::decode(&mut reader).unwrap(),
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("INCRBY".to_string())),
            RespValue::BulkString(Some("counter".to_string())),
            RespValue::BulkString(Some("-5".to_string())),
        ])),
        "AOF should contain INCRBY"
    );
}

#[tokio::test]
async fn test_decrby_returning_zero_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$7\r\ncounter\r\n$1\r\n5\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // DECRBY by 5 from 5 returns Integer(0) — a real change, so it must be written to the AOF
    client
        .write_all(b"*3\r\n$6\r\nDECRBY\r\n$7\r\ncounter\r\n$1\r\n5\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    assert!(resp2::decode(&mut reader).is_ok(), "AOF should contain SET");
    assert_eq!(
        resp2::decode(&mut reader).unwrap(),
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("DECRBY".to_string())),
            RespValue::BulkString(Some("counter".to_string())),
            RespValue::BulkString(Some("5".to_string())),
        ])),
        "AOF should contain DECRBY"
    );
}

#[tokio::test]
async fn test_pexpire_written_as_pexpireat_to_aof() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();

    let handle = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        Handler::new(socket, Executor::new(Store::new(), false), Some(aof_writer))
            .run_handler()
            .await
            .unwrap();
    });

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$7\r\nPEXPIRE\r\n$3\r\nfoo\r\n$7\r\n3600000\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    drop(client);
    handle.await.unwrap();

    let aof_contents = std::fs::read_to_string(&aof_path).unwrap();
    assert!(
        aof_contents.contains("PEXPIREAT"),
        "AOF should contain PEXPIREAT"
    );
    assert!(
        !aof_contents.contains("PEXPIRE\r\n"),
        "AOF should not contain raw PEXPIRE"
    );

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let expected_deadline_ms = now_ms + 3_600_000;
    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    resp2::decode(&mut reader).unwrap(); // consume the SET command
    let pexpireat = resp2::decode(&mut reader).unwrap();
    if let RespValue::Array(Some(args)) = pexpireat {
        if let RespValue::BulkString(Some(deadline_str)) = &args[2] {
            let deadline_ms: u64 = deadline_str.parse().unwrap();
            let delta = deadline_ms.abs_diff(expected_deadline_ms);
            assert!(
                delta < 5_000,
                "PEXPIREAT deadline should be within 5s of expected: got {deadline_ms}, expected ~{expected_deadline_ms}"
            );
        } else {
            panic!("expected bulk string deadline");
        }
    } else {
        panic!("expected PEXPIREAT array");
    }
}

#[tokio::test]
async fn test_expireat_written_to_aof() {
    let dir = tempfile::tempdir().unwrap();
    let aof_path = dir.path().join("appendonly.aof");
    let aof_writer = AofWriter::new(&aof_path, AppendFSyncMode::No).unwrap();
    let (addr, handle) = start_handler_with_aof(aof_writer).await;

    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n")
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(&expireat_cmd("foo", 3600)).await.unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    drop(client);
    handle.await.unwrap();

    let aof_bytes = std::fs::read(&aof_path).unwrap();
    let mut reader = std::io::BufReader::new(aof_bytes.as_slice());
    resp2::decode(&mut reader).unwrap(); // consume the SET command
    let expireat = resp2::decode(&mut reader).unwrap();
    if let RespValue::Array(Some(args)) = expireat {
        assert_eq!(args[0], RespValue::BulkString(Some("EXPIREAT".to_string())));
        assert_eq!(args[1], RespValue::BulkString(Some("foo".to_string())));
    } else {
        panic!("expected EXPIREAT array");
    }
}

/// Builds a SET command with key, value, and any additional option tokens.
fn set_cmd(key: &str, value: &str, opts: &[&str]) -> Vec<u8> {
    let mut parts = vec![
        RespValue::BulkString(Some("SET".to_string())),
        RespValue::BulkString(Some(key.to_string())),
        RespValue::BulkString(Some(value.to_string())),
    ];
    for opt in opts {
        parts.push(RespValue::BulkString(Some(opt.to_string())));
    }
    resp2::encode(&RespValue::Array(Some(parts)))
}

// --- NX ---

#[tokio::test]
async fn test_set_nx_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["NX"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_nx_existing_key() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["NX"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_nx_existing_key_value_unchanged() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["NX"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

// --- XX ---

#[tokio::test]
async fn test_set_xx_existing_key() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["XX"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_xx_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["XX"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_xx_missing_key_not_created() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["XX"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

// --- GET ---

#[tokio::test]
async fn test_set_get_no_previous_value() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["GET"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_get_with_previous_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["GET"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

// --- EX ---

#[tokio::test]
async fn test_set_ex() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["EX", "60"]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

// --- PX ---

#[tokio::test]
async fn test_set_px() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["PX", "60000"]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

// --- EXAT ---

#[tokio::test]
async fn test_set_exat() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    let deadline = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 60;
    client
        .write_all(&set_cmd("foo", "bar", &["EXAT", &deadline.to_string()]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

// --- PXAT ---

#[tokio::test]
async fn test_set_pxat() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    let deadline = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 60_000;
    client
        .write_all(&set_cmd("foo", "bar", &["PXAT", &deadline.to_string()]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

// --- KEEPTTL ---

#[tokio::test]
async fn test_set_keepttl_preserves_ttl() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["EX", "60"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&set_cmd("foo", "newval", &["KEEPTTL"]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

#[tokio::test]
async fn test_set_without_keepttl_clears_ttl() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["EX", "60"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&set_cmd("foo", "newval", &[]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(-1));
}

// --- IFEQ ---

#[tokio::test]
async fn test_set_ifeq_matching_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFEQ", "bar"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_ifeq_non_matching_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFEQ", "wrong"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_ifeq_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFEQ", "bar"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

// --- IFNE ---

#[tokio::test]
async fn test_set_ifne_non_matching_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFNE", "other"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_ifne_matching_value() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFNE", "bar"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_ifne_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFNE", "bar"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

// --- IFDEQ ---

#[tokio::test]
async fn test_set_ifdeq_matching_digest() {
    use xxhash_rust::xxh3::xxh3_64;

    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    let digest = format!("{:016x}", xxh3_64(b"bar"));
    client
        .write_all(&set_cmd("foo", "newval", &["IFDEQ", &digest]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_ifdeq_non_matching_digest() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFDEQ", "0"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_ifdeq_missing_key() {
    use xxhash_rust::xxh3::xxh3_64;

    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    let digest = format!("{:016x}", xxh3_64(b"bar"));
    client
        .write_all(&set_cmd("foo", "newval", &["IFDEQ", &digest]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

// --- IFDNE ---

#[tokio::test]
async fn test_set_ifdne_non_matching_digest() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFDNE", "0"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));
}

#[tokio::test]
async fn test_set_ifdne_matching_digest() {
    use xxhash_rust::xxh3::xxh3_64;

    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    let digest = format!("{:016x}", xxh3_64(b"bar"));
    client
        .write_all(&set_cmd("foo", "newval", &["IFDNE", &digest]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_set_ifdne_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["IFDNE", "0"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

// --- Combinations ---

/// Builds a push command (LPUSH / RPUSH / LPUSHX / RPUSHX) with one or more elements.
fn push_cmd(cmd: &str, key: &str, elements: &[&str]) -> Vec<u8> {
    let mut parts = vec![
        RespValue::BulkString(Some(cmd.to_string())),
        RespValue::BulkString(Some(key.to_string())),
    ];
    for el in elements {
        parts.push(RespValue::BulkString(Some(el.to_string())));
    }
    resp2::encode(&RespValue::Array(Some(parts)))
}

const WRONGTYPE_ERROR: &str = "WRONGTYPE Operation against a key holding the wrong kind of value";

// --- LPUSH ---

#[tokio::test]
async fn test_lpush_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSH", "list", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_lpush_accumulates_length() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("LPUSH", "list", &["b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_lpush_multiple_elements() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSH", "list", &["a", "b", "c"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_lpush_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSH", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- RPUSH ---

#[tokio::test]
async fn test_rpush_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_rpush_accumulates_length() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("RPUSH", "list", &["b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_rpush_multiple_elements() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a", "b", "c"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_rpush_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- LPUSHX ---

#[tokio::test]
async fn test_lpushx_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSHX", "list", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_lpushx_existing_list() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("LPUSHX", "list", &["b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_lpushx_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("LPUSHX", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- RPUSHX ---

#[tokio::test]
async fn test_rpushx_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSHX", "list", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_rpushx_existing_list() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("RPUSHX", "list", &["b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_rpushx_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSHX", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

/// Builds a pop command (LPOP / RPOP) with an optional count.
fn pop_cmd(cmd: &str, key: &str, count: Option<u64>) -> Vec<u8> {
    let mut parts = vec![
        RespValue::BulkString(Some(cmd.to_string())),
        RespValue::BulkString(Some(key.to_string())),
    ];
    if let Some(n) = count {
        parts.push(RespValue::BulkString(Some(n.to_string())));
    }
    resp2::encode(&RespValue::Array(Some(parts)))
}

// --- LPOP ---

#[tokio::test]
async fn test_lpop_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("LPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_lpop_without_count_returns_bulk_string() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("LPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("a".to_string())));
}

#[tokio::test]
async fn test_lpop_with_count_returns_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("LPOP", "list", Some(2)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("a".to_string())),
            RespValue::BulkString(Some("b".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_lpop_removes_key_when_list_exhausted() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("LPOP", "list", None))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("LPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_lpop_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("LPOP", "key", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- RPOP ---

#[tokio::test]
async fn test_rpop_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("RPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_rpop_without_count_returns_bulk_string() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("RPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("b".to_string())));
}

#[tokio::test]
async fn test_rpop_with_count_returns_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("RPOP", "list", Some(2)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("c".to_string())),
            RespValue::BulkString(Some("b".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_rpop_removes_key_when_list_exhausted() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "list", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("RPOP", "list", None))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("RPOP", "list", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_rpop_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("RPOP", "key", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- LLEN ---

#[tokio::test]
async fn test_llen_missing_key_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$4\r\nLLEN\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_llen_returns_list_length() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$4\r\nLLEN\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_llen_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$4\r\nLLEN\r\n$3\r\nkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_llen_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nLLEN\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- LINDEX ---

#[tokio::test]
async fn test_lindex_missing_key_returns_nil() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$1\r\n0\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_lindex_returns_element_at_positive_index() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("b".to_string())));
}

#[tokio::test]
async fn test_lindex_returns_element_at_negative_index() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("c".to_string())));
}

#[tokio::test]
async fn test_lindex_out_of_bounds_returns_nil() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$2\r\n99\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_lindex_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$3\r\nkey\r\n$1\r\n0\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_lindex_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- LSET ---

#[tokio::test]
async fn test_lset_sets_element_at_positive_index() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LSET mylist 1 x
    client
        .write_all(b"*4\r\n$4\r\nLSET\r\n$6\r\nmylist\r\n$1\r\n1\r\n$1\r\nx\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // Verify via LINDEX
    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("x".to_string())));
}

#[tokio::test]
async fn test_lset_sets_element_at_negative_index() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LSET mylist -1 z
    client
        .write_all(b"*4\r\n$4\r\nLSET\r\n$6\r\nmylist\r\n$2\r\n-1\r\n$1\r\nz\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    // Verify via LINDEX
    client
        .write_all(b"*3\r\n$6\r\nLINDEX\r\n$6\r\nmylist\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("z".to_string())));
}

#[tokio::test]
async fn test_lset_missing_key_returns_error() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LSET missing 0 x
    client
        .write_all(b"*4\r\n$4\r\nLSET\r\n$7\r\nmissing\r\n$1\r\n0\r\n$1\r\nx\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_lset_out_of_bounds_returns_error() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LSET mylist 99 x
    client
        .write_all(b"*4\r\n$4\r\nLSET\r\n$6\r\nmylist\r\n$2\r\n99\r\n$1\r\nx\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_lset_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LSET key 0 x
    client
        .write_all(b"*4\r\n$4\r\nLSET\r\n$3\r\nkey\r\n$1\r\n0\r\n$1\r\nx\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_lset_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LSET mylist 0  (missing element)
    client
        .write_all(b"*3\r\n$4\r\nLSET\r\n$6\r\nmylist\r\n$1\r\n0\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- LRANGE ---

#[tokio::test]
async fn test_lrange_missing_key_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LRANGE missing 0 -1
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$7\r\nmissing\r\n$1\r\n0\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_lrange_returns_full_range() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LRANGE mylist 0 -1
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$1\r\n0\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("a".to_string())),
            RespValue::BulkString(Some("b".to_string())),
            RespValue::BulkString(Some("c".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_lrange_returns_subset_with_positive_indices() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c", "d"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LRANGE mylist 1 2
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$1\r\n1\r\n$1\r\n2\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("b".to_string())),
            RespValue::BulkString(Some("c".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_lrange_returns_subset_with_negative_indices() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c", "d"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LRANGE mylist -2 -1
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$2\r\n-2\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("c".to_string())),
            RespValue::BulkString(Some("d".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_lrange_start_greater_than_stop_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LRANGE mylist 2 1
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$1\r\n2\r\n$1\r\n1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_lrange_clamps_stop_beyond_list_length() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // LRANGE mylist 0 99
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$1\r\n0\r\n$2\r\n99\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::BulkString(Some("a".to_string())),
            RespValue::BulkString(Some("b".to_string())),
            RespValue::BulkString(Some("c".to_string())),
        ]))
    );
}

#[tokio::test]
async fn test_lrange_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LRANGE key 0 -1
    client
        .write_all(b"*4\r\n$6\r\nLRANGE\r\n$3\r\nkey\r\n$1\r\n0\r\n$2\r\n-1\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_lrange_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    // LRANGE mylist 0  (missing stop)
    client
        .write_all(b"*3\r\n$6\r\nLRANGE\r\n$6\r\nmylist\r\n$1\r\n0\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

#[tokio::test]
async fn test_set_nx_with_ex() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "bar", &["NX", "EX", "60"]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::SimpleString("OK".to_string()));

    client
        .write_all(b"*2\r\n$3\r\nTTL\r\n$3\r\nfoo\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Integer(secs) => assert!(secs > 0 && secs <= 60),
        _ => panic!("expected integer TTL"),
    }
}

#[tokio::test]
async fn test_set_xx_with_get() {
    let store = Store::new();
    store.set_string("foo", "bar");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&set_cmd("foo", "newval", &["XX", "GET"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(Some("bar".to_string())));
}

// --- SADD ---

#[tokio::test]
async fn test_sadd_missing_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_sadd_multiple_elements() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_sadd_dedupes_members_in_same_call() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "a", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_sadd_returns_count_of_newly_added_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_sadd_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

// --- SMEMBERS ---

/// Unwraps a `RespValue::Array` of bulk strings into a `HashSet` for order-independent
/// comparison, since SMEMBERS returns members from a `HashSet` in no particular order.
fn members_set(response: RespValue) -> HashSet<String> {
    match response {
        RespValue::Array(Some(items)) => items
            .into_iter()
            .map(|item| match item {
                RespValue::BulkString(Some(s)) => s,
                other => panic!("expected bulk string, got {other:?}"),
            })
            .collect(),
        other => panic!("expected array, got {other:?}"),
    }
}

#[tokio::test]
async fn test_smembers_missing_key_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_smembers_returns_all_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["a".to_string(), "b".to_string(), "c".to_string()])
    );
}

#[tokio::test]
async fn test_smembers_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$3\r\nkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_smembers_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$8\r\nSMEMBERS\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SISMEMBER ---

/// Builds an SISMEMBER command with a key and a single member.
fn sismember_cmd(key: &str, member: &str) -> Vec<u8> {
    resp2::encode(&RespValue::Array(Some(vec![
        RespValue::BulkString(Some("SISMEMBER".to_string())),
        RespValue::BulkString(Some(key.to_string())),
        RespValue::BulkString(Some(member.to_string())),
    ])))
}

#[tokio::test]
async fn test_sismember_missing_key_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&sismember_cmd("missing", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_sismember_returns_one_when_member_present() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&sismember_cmd("myset", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_sismember_returns_zero_when_member_absent() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&sismember_cmd("myset", "b"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_sismember_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(&sismember_cmd("key", "a")).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_sismember_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$9\r\nSISMEMBER\r\n$3\r\nkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SMISMEMBER ---

#[tokio::test]
async fn test_smismember_missing_key_returns_all_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SMISMEMBER", "missing", &["a", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![RespValue::Integer(0), RespValue::Integer(0)]))
    );
}

#[tokio::test]
async fn test_smismember_returns_flag_per_member_in_order() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SMISMEMBER", "myset", &["a", "c", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![
            RespValue::Integer(1),
            RespValue::Integer(0),
            RespValue::Integer(1),
        ]))
    );
}

#[tokio::test]
async fn test_smismember_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SMISMEMBER", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_smismember_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$10\r\nSMISMEMBER\r\n$3\r\nkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SRANDMEMBER ---

/// Builds an SRANDMEMBER command with an optional (possibly negative) count.
fn srandmember_cmd(key: &str, count: Option<i64>) -> Vec<u8> {
    let mut parts = vec![
        RespValue::BulkString(Some("SRANDMEMBER".to_string())),
        RespValue::BulkString(Some(key.to_string())),
    ];
    if let Some(n) = count {
        parts.push(RespValue::BulkString(Some(n.to_string())));
    }
    resp2::encode(&RespValue::Array(Some(parts)))
}

#[tokio::test]
async fn test_srandmember_missing_key_without_count_returns_nil() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&srandmember_cmd("missing", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_srandmember_missing_key_with_count_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&srandmember_cmd("missing", Some(3)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_srandmember_without_count_returns_single_bulk_string_and_does_not_remove() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&srandmember_cmd("myset", None))
        .await
        .unwrap();

    let member = match resp2::decode_async(&mut client).await.unwrap() {
        RespValue::BulkString(Some(s)) => s,
        other => panic!("expected bulk string, got {other:?}"),
    };
    assert!(["a", "b", "c"].contains(&member.as_str()));

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_srandmember_with_positive_count_returns_distinct_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&srandmember_cmd("myset", Some(2)))
        .await
        .unwrap();

    let members = members_set(resp2::decode_async(&mut client).await.unwrap());
    assert_eq!(members.len(), 2);
    assert!(members.is_subset(&HashSet::from([
        "a".to_string(),
        "b".to_string(),
        "c".to_string()
    ])));

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_srandmember_with_count_exceeding_size_returns_all_distinct_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&srandmember_cmd("myset", Some(10)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["a".to_string(), "b".to_string()])
    );
}

#[tokio::test]
async fn test_srandmember_with_negative_count_allows_duplicates() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&srandmember_cmd("myset", Some(-5)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    match response {
        RespValue::Array(Some(items)) => {
            assert_eq!(items.len(), 5);
            for item in items {
                assert_eq!(item, RespValue::BulkString(Some("a".to_string())));
            }
        }
        other => panic!("expected array, got {other:?}"),
    }
}

#[tokio::test]
async fn test_srandmember_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&srandmember_cmd("key", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_srandmember_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*1\r\n$11\r\nSRANDMEMBER\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SCARD ---

#[tokio::test]
async fn test_scard_missing_key_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$7\r\nmissing\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_scard_returns_member_count() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(3));
}

#[tokio::test]
async fn test_scard_does_not_count_duplicates() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_scard_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$3\r\nkey\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_scard_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$5\r\nSCARD\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SMOVE ---

/// Builds an SMOVE command with a source key, destination key, and member.
fn smove_cmd(source: &str, destination: &str, member: &str) -> Vec<u8> {
    resp2::encode(&RespValue::Array(Some(vec![
        RespValue::BulkString(Some("SMOVE".to_string())),
        RespValue::BulkString(Some(source.to_string())),
        RespValue::BulkString(Some(destination.to_string())),
        RespValue::BulkString(Some(member.to_string())),
    ])))
}

#[tokio::test]
async fn test_smove_missing_source_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "dst", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("missing", "dst", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_smove_member_not_in_source_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "src", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("src", "dst", "b"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_smove_moves_member_and_creates_destination() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "src", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("src", "dst", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$3\r\nsrc\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(members_set(response), HashSet::from(["b".to_string()]));

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$3\r\ndst\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(members_set(response), HashSet::from(["a".to_string()]));
}

#[tokio::test]
async fn test_smove_moves_member_to_existing_destination_set() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "src", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SADD", "dst", &["b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("src", "dst", "a"))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$3\r\ndst\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["a".to_string(), "b".to_string()])
    );
}

#[tokio::test]
async fn test_smove_removes_source_key_when_set_exhausted() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "src", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("src", "dst", "a"))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$3\r\nsrc\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_smove_wrongtype_source() {
    let store = Store::new();
    store.set_string("src", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&smove_cmd("src", "dst", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_smove_wrongtype_destination() {
    let store = Store::new();
    store.set_string("dst", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "src", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&smove_cmd("src", "dst", "a"))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_smove_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(b"*2\r\n$5\r\nSMOVE\r\n$3\r\nsrc\r\n")
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SPOP ---

#[tokio::test]
async fn test_spop_missing_key_without_count_returns_nil() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("SPOP", "missing", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::BulkString(None));
}

#[tokio::test]
async fn test_spop_missing_key_with_count_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("SPOP", "missing", Some(2)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_spop_without_count_returns_single_bulk_string() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("SPOP", "myset", None))
        .await
        .unwrap();

    let popped = match resp2::decode_async(&mut client).await.unwrap() {
        RespValue::BulkString(Some(s)) => s,
        other => panic!("expected bulk string, got {other:?}"),
    };
    assert!(["a", "b", "c"].contains(&popped.as_str()));

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));
}

#[tokio::test]
async fn test_spop_with_count_returns_array_of_distinct_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("SPOP", "myset", Some(2)))
        .await
        .unwrap();

    let popped = members_set(resp2::decode_async(&mut client).await.unwrap());
    assert_eq!(popped.len(), 2);
    assert!(popped.is_subset(&HashSet::from([
        "a".to_string(),
        "b".to_string(),
        "c".to_string()
    ])));

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_spop_with_count_exceeding_size_returns_all_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("SPOP", "myset", Some(10)))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["a".to_string(), "b".to_string()])
    );
}

#[tokio::test]
async fn test_spop_removes_key_when_set_exhausted() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&pop_cmd("SPOP", "myset", None))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(b"*2\r\n$5\r\nSCARD\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_spop_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&pop_cmd("SPOP", "key", None))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_spop_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nSPOP\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- SREM ---

#[tokio::test]
async fn test_srem_missing_key_returns_zero() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SREM", "missing", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(0));
}

#[tokio::test]
async fn test_srem_removes_present_members() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a", "b", "c"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SREM", "myset", &["a", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(2));

    client
        .write_all(b"*2\r\n$8\r\nSMEMBERS\r\n$5\r\nmyset\r\n")
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(members_set(response), HashSet::from(["c".to_string()]));
}

#[tokio::test]
async fn test_srem_only_counts_members_that_were_present() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SREM", "myset", &["a", "b"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Integer(1));
}

#[tokio::test]
async fn test_srem_wrongtype() {
    let store = Store::new();
    store.set_string("key", "val");

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SREM", "key", &["a"]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::SimpleError(WRONGTYPE_ERROR.to_string())
    );
}

#[tokio::test]
async fn test_srem_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nSREM\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}

// --- KEYS ---

#[tokio::test]
async fn test_keys_star_returns_all_keys() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    for key in ["foo", "bar"] {
        client
            .write_all(&push_cmd("SET", key, &["val"]))
            .await
            .unwrap();
        resp2::decode_async(&mut client).await.unwrap();
    }

    client.write_all(&push_cmd("KEYS", "*", &[])).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["foo".to_string(), "bar".to_string()])
    );
}

#[tokio::test]
async fn test_keys_matches_keys_of_every_type() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SET", "mystr", &["val"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("RPUSH", "mylist", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("SADD", "myset", &["a"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client.write_all(&push_cmd("KEYS", "*", &[])).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from([
            "mystr".to_string(),
            "mylist".to_string(),
            "myset".to_string()
        ])
    );
}

#[tokio::test]
async fn test_keys_prefix_pattern() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    for key in ["user:1", "user:2", "session:1"] {
        client
            .write_all(&push_cmd("SET", key, &["val"]))
            .await
            .unwrap();
        resp2::decode_async(&mut client).await.unwrap();
    }

    client
        .write_all(&push_cmd("KEYS", "user:*", &[]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        members_set(response),
        HashSet::from(["user:1".to_string(), "user:2".to_string()])
    );
}

#[tokio::test]
async fn test_keys_empty_store_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(&push_cmd("KEYS", "*", &[])).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_keys_no_match_returns_empty_array() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SET", "foo", &["val"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    client
        .write_all(&push_cmd("KEYS", "bar*", &[]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_keys_unterminated_character_class_is_not_an_error() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SET", "foo", &["val"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();
    client
        .write_all(&push_cmd("SET", "f", &["val"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // `[foo` is the class {f, o} over a single character, so it matches "f" but not "foo".
    client
        .write_all(&push_cmd("KEYS", "[foo", &[]))
        .await
        .unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![RespValue::BulkString(Some("f".to_string()))]))
    );
}

#[tokio::test]
async fn test_keys_star_matches_the_empty_key() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client
        .write_all(&push_cmd("SET", "", &["val"]))
        .await
        .unwrap();
    resp2::decode_async(&mut client).await.unwrap();

    // Redis reports the empty key for `*` through its all-keys shortcut, but not for `**`.
    client.write_all(&push_cmd("KEYS", "*", &[])).await.unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(
        response,
        RespValue::Array(Some(vec![RespValue::BulkString(Some("".to_string()))]))
    );

    client
        .write_all(&push_cmd("KEYS", "**", &[]))
        .await
        .unwrap();
    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(response, RespValue::Array(Some(vec![])));
}

#[tokio::test]
async fn test_keys_skips_expired_key() {
    use std::time::{Duration, Instant};
    let store = Store::new();
    store.set_string("live", "a");
    store.set_string("expired", "b");
    store.set_ttl("expired", Instant::now() - Duration::from_secs(1));

    let addr = start_handler_with_store(store).await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(&push_cmd("KEYS", "*", &[])).await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert_eq!(members_set(response), HashSet::from(["live".to_string()]));
}

#[tokio::test]
async fn test_keys_wrong_arity() {
    let addr = start_handler().await;
    let mut client = BufReader::new(TcpStream::connect(addr).await.unwrap());

    client.write_all(b"*1\r\n$4\r\nKEYS\r\n").await.unwrap();

    let response = resp2::decode_async(&mut client).await.unwrap();
    assert!(matches!(response, RespValue::SimpleError(_)));
}
