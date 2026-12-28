use chrono::{Duration, Utc};
use localdev_domains::{
    ConflictKind, DiffLineKind, DomainError, HELPER_REQUEST_SCHEMA_VERSION, HelperOperation,
    HelperRequest, HostsEntry, MANAGED_BLOCK_END, MANAGED_BLOCK_START, MAX_MANAGED_ENTRIES,
    build_hosts_diff_preview, compute_bytes_sha256, detect_external_conflicts, parse_hosts_bytes,
    render_hosts_bytes, validate_helper_request, validate_local_domain, validate_loopback_ip,
    validate_sha256_hex,
};

#[test]
fn validate_local_domain_enforces_strict_rfc2606_test_tld() {
    assert_eq!(validate_local_domain("myapp.test").unwrap(), "myapp.test");
    assert_eq!(
        validate_local_domain("  Laravel-App.Test ").unwrap(),
        "laravel-app.test"
    );
    assert_eq!(
        validate_local_domain("api.client-project.test").unwrap(),
        "api.client-project.test"
    );

    for bad in [
        "",
        "   ",
        "test",
        ".test",
        "localhost",
        "google.com",
        "myapp.dev",
        "myapp.local",
        "*.test",
        "myapp.test:8080",
        "http://myapp.test",
        "myapp.test/admin",
        "my_app.test",
        "my app.test",
        "my..app.test",
        ".myapp.test",
        "myapp.test.",
        "-myapp.test",
        "myapp-.test",
        "myapp.test\r\n1.2.3.4 bank.test",
        "myapp.test#comment",
        "127.0.0.1",
        "münchen.test",
    ] {
        assert!(
            validate_local_domain(bad).is_err(),
            "Expected domain rejection for '{bad}'"
        );
    }

    let long_label = format!("{}.test", "a".repeat(64));
    assert!(validate_local_domain(&long_label).is_err());

    let too_long = format!(
        "{}.{}.{}.{}.test",
        "a".repeat(62),
        "b".repeat(62),
        "c".repeat(62),
        "d".repeat(62)
    );
    assert!(validate_local_domain(&too_long).is_err());
}

#[test]
fn validate_loopback_ip_allows_only_ipv4_and_ipv6_loopback() {
    assert_eq!(validate_loopback_ip("127.0.0.1").unwrap(), "127.0.0.1");
    assert_eq!(validate_loopback_ip("::1").unwrap(), "::1");
    for bad in ["0.0.0.0", "127.0.0.2", "192.168.1.10", "8.8.8.8", ""] {
        assert!(
            validate_loopback_ip(bad).is_err(),
            "Expected IP rejection for '{bad}'"
        );
    }
}

#[test]
fn parser_and_renderer_preserve_unrelated_bytes_bom_and_line_endings() {
    let mut raw = Vec::new();
    raw.extend_from_slice(b"\xEF\xBB\xBF# Header comment (Laragon untouched)\r\n");
    raw.extend_from_slice(b"127.0.0.1\tlegacy-laragon.test\t# inline tab comment\r\n");
    // Include valid legacy non-UTF-8 byte (Windows-1252 é = 0xE9) in a comment outside the block.
    raw.extend_from_slice(b"# Caf\xE9 note\r\n");

    let parsed = parse_hosts_bytes(&raw).unwrap();
    assert!(parsed.has_bom);
    assert_eq!(parsed.eol, "\r\n");
    assert!(!parsed.has_managed_block);
    assert_eq!(parsed.external_entries.len(), 1);
    assert_eq!(parsed.external_entries[0].domain, "legacy-laragon.test");

    let entries = vec![
        HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "beta.test".into(),
        },
        HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "alpha.test".into(),
        },
        HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "alpha.test".into(), // duplicate inside desired set must dedup
        },
    ];
    let updated = render_hosts_bytes(&parsed, &entries).unwrap();
    assert!(
        updated.starts_with(&raw),
        "Prefix bytes outside block must remain byte-for-byte identical!"
    );
    let updated_text = String::from_utf8_lossy(&updated);
    assert!(updated_text.contains(MANAGED_BLOCK_START));
    assert!(updated_text.contains("127.0.0.1 alpha.test\r\n127.0.0.1 beta.test\r\n"));
    assert_eq!(updated_text.matches("127.0.0.1 alpha.test").count(), 1);
    assert!(updated_text.contains(MANAGED_BLOCK_END));

    // Re-applying same entries is idempotent (byte-for-byte identical).
    let parsed2 = parse_hosts_bytes(&updated).unwrap();
    assert!(parsed2.has_managed_block);
    assert_eq!(parsed2.managed_entries.len(), 2);
    let updated_again = render_hosts_bytes(&parsed2, &entries).unwrap();
    assert_eq!(updated_again, updated);

    // Removing all managed entries strips the marker block cleanly and preserves prefix/suffix.
    let mut with_suffix = updated.clone();
    with_suffix.extend_from_slice(b"# Trailing user comment\r\n192.168.1.50 nas.local\r\n");
    let parsed3 = parse_hosts_bytes(&with_suffix).unwrap();
    let removed = render_hosts_bytes(&parsed3, &[]).unwrap();
    let removed_text = String::from_utf8_lossy(&removed);
    assert!(!removed_text.contains(MANAGED_BLOCK_START));
    assert!(!removed_text.contains("alpha.test"));
    assert!(removed.starts_with(&raw));
    assert!(removed.ends_with(b"# Trailing user comment\r\n192.168.1.50 nas.local\r\n"));
}

#[test]
fn parser_preserves_lf_line_endings_and_refuses_malformed_markers() {
    let lf = b"# unix style\n127.0.0.1 existing.test\n";
    let parsed = parse_hosts_bytes(lf).unwrap();
    assert_eq!(parsed.eol, "\n");
    let out = render_hosts_bytes(
        &parsed,
        &[HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "myapp.test".into(),
        }],
    )
    .unwrap();
    assert!(!out.windows(2).any(|w| w == b"\r\n"));

    let unclosed = format!("{MANAGED_BLOCK_START}\r\n127.0.0.1 a.test\r\n");
    assert!(matches!(
        parse_hosts_bytes(unclosed.as_bytes()),
        Err(DomainError::MalformedMarkers(_))
    ));

    let inverted = format!("{MANAGED_BLOCK_END}\r\n{MANAGED_BLOCK_START}\r\n");
    assert!(matches!(
        parse_hosts_bytes(inverted.as_bytes()),
        Err(DomainError::MalformedMarkers(_))
    ));

    let duplicated =
        format!("{MANAGED_BLOCK_START}\r\n{MANAGED_BLOCK_START}\r\n{MANAGED_BLOCK_END}\r\n");
    assert!(matches!(
        parse_hosts_bytes(duplicated.as_bytes()),
        Err(DomainError::MalformedMarkers(_))
    ));
}

#[test]
fn diff_preview_detects_conflicts_and_blocks_apply_when_conflicting() {
    let raw = b"127.0.0.1 laragon-site.test\r\n192.168.1.50 office-app.test\r\n";

    let conflicts = detect_external_conflicts(
        raw,
        &[
            HostsEntry {
                ip: "127.0.0.1".into(),
                domain: "laragon-site.test".into(),
            },
            HostsEntry {
                ip: "127.0.0.1".into(),
                domain: "office-app.test".into(),
            },
            HostsEntry {
                ip: "127.0.0.1".into(),
                domain: "fresh-app.test".into(),
            },
        ],
    )
    .unwrap();
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0].kind, ConflictKind::ExternalLoopback);
    assert_eq!(conflicts[1].kind, ConflictKind::ExternalNonLoopback);

    let preview_conflict = build_hosts_diff_preview(
        raw,
        &[HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "laragon-site.test".into(),
        }],
    )
    .unwrap();
    assert!(preview_conflict.has_changes);
    assert!(!preview_conflict.can_apply);

    let preview_ok = build_hosts_diff_preview(
        raw,
        &[HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "fresh-app.test".into(),
        }],
    )
    .unwrap();
    assert!(preview_ok.has_changes);
    assert!(preview_ok.can_apply);
    assert_eq!(preview_ok.added.len(), 1);
    assert!(
        preview_ok
            .diff_lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Add && l.text == "127.0.0.1 fresh-app.test")
    );
    assert_eq!(preview_ok.expected_hosts_sha256, compute_bytes_sha256(raw));
}

#[test]
fn validate_helper_request_enforces_schema_expiry_unknown_fields_and_caps() {
    let now = Utc::now();
    let valid_hash = "a".repeat(64);
    let ok = HelperRequest {
        schema: HELPER_REQUEST_SCHEMA_VERSION,
        nonce: "nonce-12345678".into(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::seconds(60)).to_rfc3339(),
        operation: HelperOperation::ApplyManagedHosts,
        expected_hosts_sha256: valid_hash.clone(),
        entries: vec![HostsEntry {
            ip: "127.0.0.1".into(),
            domain: "myapp.test".into(),
        }],
    };
    assert_eq!(validate_helper_request(&ok, now).unwrap().len(), 1);

    // Unknown field MUST fail serde deserialization.
    let raw_unknown = r#"{"schema":1,"nonce":"12345678","created_at":"2026-12-29T00:00:00Z","expires_at":"2026-12-29T00:01:00Z","operation":"apply_managed_hosts","expected_hosts_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","entries":[],"target_path":"C:\\evil"}"#;
    assert!(serde_json::from_str::<HelperRequest>(raw_unknown).is_err());

    // Expired request rejected.
    let mut expired = ok.clone();
    expired.created_at = (now - Duration::seconds(120)).to_rfc3339();
    expired.expires_at = (now - Duration::seconds(1)).to_rfc3339();
    assert!(validate_helper_request(&expired, now).is_err());

    // Remove with non-empty entries rejected.
    let mut bad_remove = ok.clone();
    bad_remove.operation = HelperOperation::RemoveManagedHosts;
    assert!(validate_helper_request(&bad_remove, now).is_err());

    // Too many entries rejected.
    let mut too_many = ok;
    too_many.entries = (0..=MAX_MANAGED_ENTRIES)
        .map(|i| HostsEntry {
            ip: "127.0.0.1".into(),
            domain: format!("app{i}.test"),
        })
        .collect();
    assert!(matches!(
        validate_helper_request(&too_many, now),
        Err(DomainError::TooManyEntries { .. })
    ));

    // Invalid SHA-256 hex rejected.
    assert!(validate_sha256_hex("short", "test").is_err());
    assert!(validate_sha256_hex(&"z".repeat(64), "test").is_err());
}

fn round_trip_add_then_remove(original: &[u8]) -> Vec<u8> {
    let parsed_orig = parse_hosts_bytes(original).unwrap();
    let entry = vec![HostsEntry {
        ip: "127.0.0.1".into(),
        domain: "localdev-phase4-smoke.test".into(),
    }];
    let with_entry = render_hosts_bytes(&parsed_orig, &entry).unwrap();
    let parsed_with = parse_hosts_bytes(&with_entry).unwrap();
    assert!(parsed_with.has_managed_block);
    assert_eq!(parsed_with.managed_entries, entry);
    render_hosts_bytes(&parsed_with, &[]).unwrap()
}

#[test]
fn add_then_remove_trailing_managed_block_restores_exact_bytes_across_formats() {
    // 1. Exact 880-byte CRLF baseline matching Windows hosts layout (ends with "ic!   \r\n").
    let mut baseline_880 = b"# Synthetic Windows hosts baseline\r\n".to_vec();
    let tail = b"ic!   \r\n";
    let pad_len = 880 - baseline_880.len() - tail.len();
    baseline_880.extend(std::iter::repeat_n(b' ', pad_len));
    baseline_880.extend_from_slice(tail);
    assert_eq!(baseline_880.len(), 880);
    let restored_880 = round_trip_add_then_remove(&baseline_880);
    assert_eq!(restored_880, baseline_880);
    assert_eq!(
        compute_bytes_sha256(&restored_880),
        compute_bytes_sha256(&baseline_880)
    );

    // 2. CRLF with single trailing newline.
    let crlf = b"# Windows hosts\r\n127.0.0.1 existing.test\r\n";
    assert_eq!(round_trip_add_then_remove(crlf), crlf);

    // 3. CRLF with double trailing newline (extra user blank line preserved).
    let crlf_double = b"# Windows hosts\r\n127.0.0.1 existing.test\r\n\r\n";
    assert_eq!(round_trip_add_then_remove(crlf_double), crlf_double);

    // 4. CRLF with UTF-8 BOM and legacy non-UTF-8 byte.
    let bom_crlf = b"\xEF\xBB\xBF# Caf\xE9 hosts\r\n127.0.0.1 existing.test\r\n";
    assert_eq!(round_trip_add_then_remove(bom_crlf), bom_crlf);

    // 5. LF with single trailing newline.
    let lf = b"# unix hosts\n127.0.0.1 existing.test\n";
    assert_eq!(round_trip_add_then_remove(lf), lf);

    // 6. LF with double trailing newline (extra user blank line preserved).
    let lf_double = b"# unix hosts\n127.0.0.1 existing.test\n\n";
    assert_eq!(round_trip_add_then_remove(lf_double), lf_double);

    // 7. Empty file.
    assert_eq!(round_trip_add_then_remove(b""), b"");

    // 8. File without trailing newline: content bytes preserved verbatim; because adding a valid
    //    managed block line requires a line terminator, removing leaves a single eol terminator
    //    (cannot distinguish 0 vs 1 original trailing eol without out-of-band backup bytes).
    let no_eol_crlf = b"# header\r\n127.0.0.1 existing.test";
    assert_eq!(
        round_trip_add_then_remove(no_eol_crlf),
        b"# header\r\n127.0.0.1 existing.test\r\n"
    );
    let no_eol_lf = b"# header\n127.0.0.1 existing.test";
    assert_eq!(
        round_trip_add_then_remove(no_eol_lf),
        b"# header\n127.0.0.1 existing.test\n"
    );

    // 9. Existing non-trailing managed block: prefix (including double newline) & suffix untouched.
    let non_trailing = format!(
        "# top\r\n\r\n{MANAGED_BLOCK_START}\r\n127.0.0.1 old.test\r\n{MANAGED_BLOCK_END}\r\n# bottom\r\n"
    );
    let parsed_nt = parse_hosts_bytes(non_trailing.as_bytes()).unwrap();
    let removed_nt = render_hosts_bytes(&parsed_nt, &[]).unwrap();
    assert_eq!(removed_nt, b"# top\r\n\r\n# bottom\r\n");

    // 10. Existing trailing managed block with NO blank separator before it: prefix untouched.
    let trailing_no_sep =
        format!("# top\r\n{MANAGED_BLOCK_START}\r\n127.0.0.1 old.test\r\n{MANAGED_BLOCK_END}\r\n");
    let parsed_tns = parse_hosts_bytes(trailing_no_sep.as_bytes()).unwrap();
    let removed_tns = render_hosts_bytes(&parsed_tns, &[]).unwrap();
    assert_eq!(removed_tns, b"# top\r\n");
}
