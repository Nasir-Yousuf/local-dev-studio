use serde::{Deserialize, Serialize};

/// Pure, deterministic, 100% offline/private error explainer mapping common Windows
/// PHP, MySQL, Apache, Composer, and Laravel error strings to plain-English causes
/// and clickable remediation targets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorExplanation {
    pub matched: bool,
    pub rule_id: Option<String>,
    pub title: String,
    pub explanation: String,
    pub likely_cause: String,
    pub remediation: String,
    pub target_section: Option<String>,
    pub remediation_label: Option<String>,
}

struct ExplainerRule {
    id: &'static str,
    patterns: &'static [&'static str],
    title: &'static str,
    explanation: &'static str,
    likely_cause: &'static str,
    remediation: &'static str,
    target_section: Option<&'static str>,
    remediation_label: Option<&'static str>,
}

const RULES: &[ExplainerRule] = &[
    ExplainerRule {
        id: "mysql_1045_access_denied",
        patterns: &["1045", "access denied for user"],
        title: "MySQL rejected the username or password",
        explanation: "Laravel or phpMyAdmin reached MySQL, but MySQL denied authentication for the configured user.",
        likely_cause: "The DB_PASSWORD or DB_USERNAME in .env does not match the MySQL user stored in Windows Credential Manager.",
        remediation: "Open the project Database tab and use Sync DB → .env or reset the scoped MySQL user password.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "mysql_2002_refused",
        patterns: &["2002", "actively refused", "connection refused"],
        title: "Cannot connect to local MySQL server",
        explanation: "No service accepted TCP connections on the configured database host and port.",
        likely_cause: "MySQL is stopped, or DB_PORT in .env does not match the active MySQL instance port (e.g., 3306 vs 3307).",
        remediation: "Start your managed MySQL instance from Databases and confirm DB_HOST=127.0.0.1 and DB_PORT matches.",
        target_section: Some("databases"),
        remediation_label: Some("Open Databases"),
    },
    ExplainerRule {
        id: "mysql_1049_unknown_db",
        patterns: &["1049", "unknown database"],
        title: "Target MySQL database does not exist",
        explanation: "Authentication succeeded, but the schema listed in DB_DATABASE has not been created yet.",
        likely_cause: "A fresh project or renamed .env references a database name that was never provisioned.",
        remediation: "Provision or create the database in Databases → MySQL or the project Database tab.",
        target_section: Some("databases"),
        remediation_label: Some("Open Databases"),
    },
    ExplainerRule {
        id: "mysql_1146_table_missing",
        patterns: &["1146", "doesn't exist", "no such table"],
        title: "Database table is missing",
        explanation: "A query tried to read or write a table that has not been created in the active database.",
        likely_cause: "Laravel migrations have not been run yet (or the project switched to a fresh SQLite/MySQL DB).",
        remediation: "Run php artisan migrate (after reviewing/confirming) in the project Artisan or Terminal tab.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "mysql_1050_table_exists",
        patterns: &["1050", "base table or view already exists"],
        title: "Migration tried to create a table that already exists",
        explanation: "A migration attempted CREATE TABLE for a table already present in the database.",
        likely_cause: "A previous migration run partially completed or the database already contains tables.",
        remediation: "Check migrate:status first. Only use migrate:fresh with an auto-snapshot if you intend to wipe local data.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "mysql_1062_duplicate_entry",
        patterns: &["1062", "duplicate entry", "unique constraint failed"],
        title: "Duplicate unique key value",
        explanation: "An INSERT or UPDATE violated a UNIQUE index or PRIMARY KEY constraint.",
        likely_cause: "Running a seeder twice or submitting a duplicate email/slug.",
        remediation: "Use updateOrCreate/firstOrCreate in seeders or adjust the conflicting record in phpMyAdmin.",
        target_section: Some("databases"),
        remediation_label: Some("Open Databases"),
    },
    ExplainerRule {
        id: "mysql_2006_gone_away",
        patterns: &["2006", "mysql server has gone away"],
        title: "MySQL closed the connection mid-query",
        explanation: "The MySQL server dropped an idle or oversized packet connection.",
        likely_cause: "A large SQL import exceeded max_allowed_packet, or MySQL restarted.",
        remediation: "Check MySQL logs and verify max_allowed_packet in your managed my.ini configuration.",
        target_section: Some("databases"),
        remediation_label: Some("Open Databases"),
    },
    ExplainerRule {
        id: "mysql_innodb_corruption",
        patterns: &["innodb", "corrupt"],
        title: "InnoDB storage warning detected",
        explanation: "MySQL reported an InnoDB page or redo-log integrity issue.",
        likely_cause: "Abrupt power loss or force-killing mysqld.exe while flushing pages.",
        remediation: "Do NOT delete your datadir. Stop MySQL gracefully if possible, back up files, and review MySQL error logs.",
        target_section: Some("logs"),
        remediation_label: Some("Open Logs"),
    },
    ExplainerRule {
        id: "laravel_missing_app_key",
        patterns: &["no application encryption key", "missingappkeyexception"],
        title: "Laravel APP_KEY is missing",
        explanation: "Laravel cannot encrypt cookies, sessions, or signed values because APP_KEY is empty.",
        likely_cause: "A newly cloned or created project hasn't generated its .env encryption key yet.",
        remediation: "Open the project Artisan tab and run key:generate (with diff preview).",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "curl_error_60_ca",
        patterns: &[
            "curl error 60",
            "ssl certificate problem",
            "unable to get local issuer certificate",
        ],
        title: "HTTPS certificate bundle (cacert.pem) missing or unwired",
        explanation: "PHP curl/OpenSSL could not verify a remote server's TLS certificate.",
        likely_cause: "curl.cainfo or openssl.cafile is not set in the active php.ini.",
        remediation: "Open Runtimes → PHP and wire the managed Mozilla cacert.pem bundle into php.ini.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "vcruntime_missing",
        patterns: &["vcruntime140", "msvcp140", "0xc0000135"],
        title: "Visual C++ Redistributable (x64) is missing",
        explanation: "A native PHP, Apache, or MySQL binary could not load Microsoft's VC++ runtime DLL.",
        likely_cause: "Fresh Windows installation without the latest x64 VC++ 2015–2022 Redistributable.",
        remediation: "Open System Doctor and use the official Microsoft download link to install VC++ Redistributable (x64).",
        target_section: Some("doctor"),
        remediation_label: Some("Open System Doctor"),
    },
    ExplainerRule {
        id: "port_conflict",
        patterns: &[
            "address already in use",
            "only one usage of each socket address",
            "port conflict",
            "10048",
        ],
        title: "TCP port is already occupied",
        explanation: "Another program (IIS, Skype, Laragon, XAMPP, or another dev server) is listening on the same port.",
        likely_cause: "Two services are configured for port 80, 3306, or 8000 simultaneously.",
        remediation: "Open System Doctor to inspect the owning PID non-destructively and switch LocalDev Studio to an alternate port.",
        target_section: Some("doctor"),
        remediation_label: Some("Open System Doctor"),
    },
    ExplainerRule {
        id: "pdo_driver_missing",
        patterns: &["could not find driver", "pdo_mysql", "pdo_sqlite"],
        title: "Required PHP PDO database extension is disabled",
        explanation: "PHP cannot talk to SQLite or MySQL because its PDO driver DLL is not loaded.",
        likely_cause: "extension=pdo_sqlite or extension=pdo_mysql is commented out in php.ini.",
        remediation: "Open Runtimes → PHP and enable pdo_sqlite / sqlite3 / pdo_mysql / mysqli.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "missing_ext_dll",
        patterns: &[
            "unable to load dynamic library",
            "php_mbstring",
            "php_curl",
            "php_openssl",
            "php_zip",
            "php_fileinfo",
        ],
        title: "PHP failed to load an extension DLL",
        explanation: "php.ini enables an extension that could not be found or loaded from ext/.",
        likely_cause: "Incorrect extension_dir or a mismatch between NTS/TS or VC++ version of the DLL.",
        remediation: "Verify extension_dir points to your managed PHP's ext/ folder in Runtimes → PHP.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "undefined_function_ext",
        patterns: &[
            "call to undefined function",
            "mb_",
            "curl_init",
            "ziparchive",
        ],
        title: "PHP extension appears disabled",
        explanation: "Code called a function provided by a PHP extension that is not currently enabled.",
        likely_cause: "A required extension (mbstring, curl, zip, intl, gd, etc.) is turned off in php.ini.",
        remediation: "Enable the missing extension in Runtimes → PHP and restart any running dev server.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "onedrive_permission_lock",
        patterns: &["onedrive", "permission denied", "access is denied", "eacc"],
        title: "Windows file permission or sync lock error",
        explanation: "A file or directory could not be written, renamed, or deleted.",
        likely_cause: "The project/Data Root is inside OneDrive/Program Files, or antivirus/editor is holding a file lock.",
        remediation: "Keep your Data Root in a short local path like C:\\LocalDev and close locked handles before retrying.",
        target_section: Some("doctor"),
        remediation_label: Some("Open System Doctor"),
    },
    ExplainerRule {
        id: "composer_class_not_found",
        patterns: &["class \"", "class not found", "vendor/autoload.php"],
        title: "PHP autoloader cannot find a class",
        explanation: "The requested class wasn't registered in Composer's autoloader.",
        likely_cause: "Missing composer install, outdated autoload cache, or a namespace/filename typo.",
        remediation: "Run composer dump-autoload or install dependencies via Runtimes → Composer.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open Composer"),
    },
    ExplainerRule {
        id: "laravel_target_class",
        patterns: &["target class [", "bindingresolutionexception"],
        title: "Laravel service container could not resolve a class",
        explanation: "A route, controller, or dependency injection binding refers to a missing class.",
        likely_cause: "Missing `use` import in routes, typo in controller name, or stale route/config cache.",
        remediation: "Run php artisan optimize:clear and verify the class namespace and import.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "laravel_419_csrf",
        patterns: &["419", "page expired", "tokenmismatchexception"],
        title: "CSRF token expired or session mismatch",
        explanation: "Laravel rejected a POST/PUT/DELETE form request because its session token was invalid.",
        likely_cause: "Missing @csrf directive, SESSION_DOMAIN mismatch, or switching between 127.0.0.1 and .test URLs.",
        remediation: "Match APP_URL to your browser URL, clear cookies, and ensure forms include @csrf.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "php_max_execution_time",
        patterns: &["maximum execution time"],
        title: "PHP script hit max_execution_time",
        explanation: "A request took longer than the configured PHP timeout.",
        likely_cause: "Heavy import, slow external HTTP call, or unindexed query during local development.",
        remediation: "Switch to the High Upload or Debug preset in Runtimes → PHP or optimize the slow task.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "php_memory_limit",
        patterns: &["allowed memory size of", "exhausted"],
        title: "PHP ran out of memory_limit",
        explanation: "A PHP process or Composer command exceeded its configured memory cap.",
        likely_cause: "Large Composer dependency resolution, image processing, or big Eloquent query.",
        remediation: "Raise memory_limit using the preset switcher in Runtimes → PHP (e.g., 512M).",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "php_post_max_size",
        patterns: &["post content-length", "post_max_size"],
        title: "Request exceeded PHP post_max_size",
        explanation: "An uploaded payload was larger than PHP's maximum POST body size.",
        likely_cause: "Default PHP limits (2M/8M) are too small for media or SQL imports.",
        remediation: "Apply the High Upload (64M/128M) preset in Runtimes → PHP.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "php_upload_max_filesize",
        patterns: &["upload_max_filesize"],
        title: "File exceeded upload_max_filesize",
        explanation: "The uploaded file is bigger than the configured PHP upload limit.",
        likely_cause: "Default upload_max_filesize is often 2M.",
        remediation: "Apply the High Upload (64M/128M) preset in Runtimes → PHP.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "composer_platform_req",
        patterns: &[
            "your lock file does not contain a compatible set",
            "requires php",
            "ext-",
        ],
        title: "Composer platform or PHP version mismatch",
        explanation: "composer.json or composer.lock requires a different PHP version or extension.",
        likely_cause: "Project was built on a newer/older PHP version or is missing an extension like ext-intl.",
        remediation: "Check the project Runtime tab compatibility report and assign a matching PHP runtime/extension.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "php_allow_url_fopen",
        patterns: &["allow_url_fopen", "https:// wrapper is disabled"],
        title: "Remote URL fopen wrapper is disabled",
        explanation: "PHP blocked opening an HTTP/HTTPS stream via file_get_contents/fopen.",
        likely_cause: "allow_url_fopen is set to Off or OpenSSL extension is disabled.",
        remediation: "Enable openssl and confirm allow_url_fopen=On in Runtimes → PHP.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
    ExplainerRule {
        id: "apache_mod_fcgid",
        patterns: &["mod_fcgid", "fcgid", "ah00526", "httpd.exe -t"],
        title: "Apache / mod_fcgid configuration or process error",
        explanation: "Apache encountered a syntax, module, or FastCGI worker issue.",
        likely_cause: "Missing mod_fcgid.so, Thread Safe PHP paired with mod_fcgid, or invalid VirtualHost directive.",
        remediation: "Run Apache config validation in Runtimes → Apache and ensure an NTS x64 PHP runtime is assigned.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open Apache Runtimes"),
    },
    ExplainerRule {
        id: "vite_manifest_missing",
        patterns: &["vite manifest not found", "public/build/manifest.json"],
        title: "Frontend Vite assets have not been built",
        explanation: "Laravel tried to load compiled CSS/JS via @vite() but public/build/manifest.json is missing.",
        likely_cause: "npm run build has not been executed and Vite dev server isn't running.",
        remediation: "Open External PowerShell for the project and run `npm install && npm run build` (or `npm run dev`).",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "laravel_storage_logs",
        patterns: &[
            "could not be opened in append mode",
            "storage/logs/laravel.log",
        ],
        title: "Laravel cannot write to storage/logs",
        explanation: "PHP does not have write permission to the project's log or cache directory.",
        likely_cause: "Read-only directory attribute, antivirus lock, or missing storage/logs folder.",
        remediation: "Ensure storage/logs and bootstrap/cache exist and are writable by your Windows user account.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "laravel_app_url_mismatch",
        patterns: &["invalid host", "mixed content", "cors policy"],
        title: "Local URL / APP_URL mismatch",
        explanation: "Browser requests were blocked or redirected to an unexpected host/scheme.",
        likely_cause: "APP_URL in .env does not match the active http://127.0.0.1:<port> or http://<name>.test address.",
        remediation: "Update APP_URL in the project .env editor to match the URL shown in LocalDev Studio.",
        target_section: Some("projects"),
        remediation_label: Some("Open Projects"),
    },
    ExplainerRule {
        id: "openssl_cafile_invalid",
        patterns: &[
            "openssl.cafile",
            "curl.cainfo",
            "failed to open stream: operation failed",
        ],
        title: "Configured CA bundle path could not be opened",
        explanation: "php.ini points to a cacert.pem file that was moved or deleted.",
        likely_cause: "Data Root was relocated or the CA bundle was never imported.",
        remediation: "Re-import and wire cacert.pem under Runtimes → PHP.",
        target_section: Some("runtimes"),
        remediation_label: Some("Open PHP Runtimes"),
    },
];

/// Matches raw error/log text against our deterministic local rule table.
/// Zero AI, zero network calls, 100% private.
pub fn explain_error_text(raw: &str) -> ErrorExplanation {
    let lower = raw.to_ascii_lowercase();
    for rule in RULES {
        if rule.patterns.iter().any(|p| lower.contains(p)) {
            return ErrorExplanation {
                matched: true,
                rule_id: Some(rule.id.into()),
                title: rule.title.into(),
                explanation: rule.explanation.into(),
                likely_cause: rule.likely_cause.into(),
                remediation: rule.remediation.into(),
                target_section: rule.target_section.map(str::to_string),
                remediation_label: rule.remediation_label.map(str::to_string),
            };
        }
    }

    ErrorExplanation {
        matched: false,
        rule_id: None,
        title: "No exact rule matched".into(),
        explanation: "LocalDev Studio's built-in offline troubleshooter didn't recognize a specific signature in this message.".into(),
        likely_cause: "It may be an application-specific exception or a less common Windows/runtime message.".into(),
        remediation: "Inspect the Unified Logs view, check System Doctor for environment issues, or export a redacted Support Bundle.".into(),
        target_section: Some("logs".into()),
        remediation_label: Some("Open Logs".into()),
    }
}

pub fn rule_count() -> usize {
    RULES.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_at_least_30_deterministic_rules() {
        assert!(rule_count() >= 30);
    }

    #[test]
    fn matches_common_windows_php_mysql_laravel_errors() {
        let e1 =
            explain_error_text("SQLSTATE[HY000] [1045] Access denied for user 'app'@'127.0.0.1'");
        assert!(e1.matched);
        assert_eq!(e1.rule_id.as_deref(), Some("mysql_1045_access_denied"));

        let e2 = explain_error_text(
            "cURL error 60: SSL certificate problem: unable to get local issuer certificate",
        );
        assert!(e2.matched);
        assert_eq!(e2.rule_id.as_deref(), Some("curl_error_60_ca"));

        let e3 = explain_error_text("No application encryption key has been specified.");
        assert!(e3.matched);
        assert_eq!(e3.rule_id.as_deref(), Some("laravel_missing_app_key"));

        let e4 = explain_error_text(
            "The code execution cannot proceed because VCRUNTIME140.dll was not found.",
        );
        assert!(e4.matched);
        assert_eq!(e4.rule_id.as_deref(), Some("vcruntime_missing"));

        let e5 = explain_error_text("SQLSTATE[HY000] [1049] Unknown database 'billing'");
        assert!(e5.matched);
        assert_eq!(e5.rule_id.as_deref(), Some("mysql_1049_unknown_db"));

        let miss = explain_error_text("completely unknown bespoke widget xyz-999");
        assert!(!miss.matched);
        assert!(miss.rule_id.is_none());
    }
}
