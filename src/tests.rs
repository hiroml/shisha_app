//! ルーターを丸ごと動かす統合テスト。閲覧権限・ミックス・在庫など、壊れると困る動作を確認する。
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use tower::ServiceExt;

struct App {
    router: Router,
    db: SqlitePool,
    upload_dir: String,
}

struct Page {
    status: StatusCode,
    location: String,
    cookie: Option<String>,
    body: String,
}

impl App {
    async fn new() -> Self {
        Self::with_google(None).await
    }

    async fn with_google(google: Option<crate::google::GoogleConfig>) -> Self {
        // 接続ごとに別のメモリDBにならないよう、1接続に固定する。
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let upload_dir = std::env::temp_dir()
            .join("shisha-cellar-tests")
            .to_string_lossy()
            .into_owned();
        let router = crate::build_app(db.clone(), upload_dir.clone(), false, google).await;
        Self {
            router,
            db,
            upload_dir,
        }
    }

    async fn send(&self, request: Request<Body>) -> Page {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let text = |name| {
            response
                .headers()
                .get(name)
                .map(|v: &header::HeaderValue| v.to_str().unwrap().to_string())
        };
        let (location, cookie) = (text(header::LOCATION), text(header::SET_COOKIE));
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        Page {
            status,
            location: location.unwrap_or_default(),
            cookie: cookie.map(|c| c.split(';').next().unwrap().to_string()),
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    }

    async fn get(&self, cookie: &str, uri: &str) -> Page {
        let request = Request::get(uri).header(header::COOKIE, cookie);
        self.send(request.body(Body::empty()).unwrap()).await
    }

    async fn post(&self, cookie: &str, uri: &str, form: &str) -> Page {
        let request = Request::post(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        self.send(request.body(Body::from(form.to_string())).unwrap())
            .await
    }

    async fn post_multipart(&self, cookie: &str, uri: &str, fields: &[(&str, &str)]) -> Page {
        let mut body = String::new();
        for (name, value) in fields {
            body += &format!(
                "--X\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
        }
        body += "--X--\r\n";
        let request = Request::post(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X");
        self.send(request.body(Body::from(body)).unwrap()).await
    }

    async fn register(&self, name: &str) -> String {
        let form = format!(
            "username={name}&display_name={name}&password=password1&password_confirm=password1"
        );
        self.post("", "/register", &form).await.cookie.unwrap()
    }

    /// ユーザー1がフレーバー2種(各100g、満タン)と、10g/20gのミックスを持つ状態を作る。
    async fn seed_mix(&self, cookie: &str) {
        for name in ["Mint", "Grape"] {
            let fields = [
                ("name", name),
                ("new_brand_name", "B"),
                ("flavor_kind", "dark"),
            ];
            let page = self.post_multipart(cookie, "/flavors", &fields).await;
            assert!(page.location.starts_with("/flavors/"), "{}", page.body);
        }
        sqlx::query("UPDATE flavors SET capacity_grams = 100")
            .execute(&self.db)
            .await
            .unwrap();
        let page = self.post_multipart(cookie, "/mixes", &MIX).await;
        assert_eq!(page.location, "/mixes/1", "{}", page.body);
    }

    async fn count(&self, table: &'static str) -> i64 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        sqlx::query_as::<_, (i64,)>(sqlx::AssertSqlSafe(sql))
            .fetch_one(&self.db)
            .await
            .unwrap()
            .0
    }

    async fn stock(&self) -> Vec<f64> {
        sqlx::query_as::<_, (f64,)>("SELECT remaining_percent FROM flavors ORDER BY id")
            .fetch_all(&self.db)
            .await
            .unwrap()
            .into_iter()
            .map(|(p,)| p)
            .collect()
    }

    async fn share_token(&self) -> String {
        sqlx::query_as::<_, (String,)>("SELECT share_token FROM users WHERE id = 1")
            .fetch_one(&self.db)
            .await
            .unwrap()
            .0
    }
}

const MIX: [(&str, &str); 7] = [
    ("name", "Night"),
    ("flavor_ids", "1"),
    ("flavor_ids", "2"),
    ("ratio_1", "40"),
    ("ratio_2", "60"),
    ("grams_1", "10"),
    ("grams_2", "20"),
];

#[tokio::test]
async fn other_users_data_requires_a_live_share_url() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    sqlx::query("UPDATE flavors SET notes = 'himitsu'")
        .execute(&app.db)
        .await
        .unwrap();
    app.post(
        &owner,
        "/mixes/1/comments",
        "body=naisho&visible_to_others=1",
    )
    .await;

    for uri in ["/users/1", "/brands/1", "/flavors/1", "/mixes/1"] {
        let page = app.get(&guest, uri).await;
        assert_eq!(page.status, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(app.get(&owner, uri).await.status, StatusCode::OK, "{uri}");
    }
    app.post(&guest, "/flavors/1/rating", "rating=1").await;
    app.post(&guest, "/mixes/1/comments", "body=hi").await;
    assert_eq!(app.count("flavor_ratings").await, 0);
    assert_eq!(app.count("mix_comments").await, 1);

    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    // 持ち主と同じ画面を、ログインしていなくても見られる。操作のボタンは出ない。
    for (path, expected) in [
        ("", "Mint"),
        ("/brands", "<div>B</div>"),
        ("/brands/1", "Mint"),
        ("/flavors?kind=dark", "該当するフレーバー: 2件"),
        ("/flavors/1", "ダーク"),
        ("/mixes", "Night"),
        ("/mixes/1", "配合"),
        ("/inventory?sort=remaining", "Grape"),
        ("/taste-categories", "柑橘"),
        ("/stats", "味の系統"),
    ] {
        let page = app.get("", &format!("{url}{path}")).await;
        assert_eq!(page.status, StatusCode::OK, "{path}");
        assert!(page.body.contains(expected), "{path}");
        assert!(!page.body.contains("<form method=\"post\""), "{path}");
        for secret in ["himitsu", "naisho"] {
            assert!(!page.body.contains(secret), "{path}");
        }
        // 共有画面の外（ログインが必要な画面）へのリンクを混ぜない。
        for link in ["/brands", "/flavors", "/mixes", "/inventory", "/uploads"] {
            assert!(!page.body.contains(&format!("\"{link}")), "{path} {link}");
        }
    }
    // メモの中身を検索で探ることもできない。
    let search = |cookie: String| {
        let uri = format!("{url}/flavors?q=himitsu");
        let app = &app;
        async move { app.get(&cookie, &uri).await.body }
    };
    assert!(search(String::new()).await.contains("フレーバー: 0件"));
    assert!(search(guest.clone()).await.contains("フレーバー: 2件"));

    // ログイン中なら、評価とコメントもできて、共有画面に戻る。
    let page = app
        .post(&guest, &format!("{url}/flavors/1/rating"), "rating=4")
        .await;
    assert_eq!(page.location, format!("{url}/flavors/1?tab=rating"));
    let page = app
        .post(&guest, &format!("{url}/mixes/1/comments"), "body=hi")
        .await;
    assert_eq!(page.location, format!("{url}/mixes/1"));
    let page = app
        .post(&guest, &format!("{url}/mixes/1/comments/2/delete"), "")
        .await;
    assert_eq!(page.location, format!("{url}/mixes/1"));
    assert_eq!(app.count("flavor_ratings").await, 1);
    assert_eq!(app.count("mix_comments").await, 1);
    let page = app
        .post("", &format!("{url}/flavors/1/rating"), "rating=1")
        .await;
    assert_eq!(page.location, "/login");

    // 閲覧できても書き換えはできない。
    for path in ["/mixes/1/delete", "/mixes/1/consume", "/flavors/1/delete"] {
        app.post(&guest, path, "").await;
        let shared = app.post(&owner, &format!("{url}{path}"), "").await;
        assert_eq!(shared.status, StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(app.stock().await, [100.0, 100.0]);
    assert_eq!(app.count("mixes").await, 1);

    app.post(&owner, "/profile/share", "").await;
    for path in ["", "/flavors/1", "/stats"] {
        let page = app.get("", &format!("{url}{path}")).await;
        assert_eq!(page.status, StatusCode::NOT_FOUND, "{path}");
    }
    let url = format!("/u/{}", app.share_token().await);
    assert_eq!(app.get("", &url).await.status, StatusCode::OK);
    app.post(&owner, "/profile/share/stop", "").await;
    assert_eq!(app.get("", &url).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn share_url_only_opens_its_owners_items() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let other = app.register("other").await;
    app.seed_mix(&owner).await;
    app.post(&other, "/profile/share", "").await;
    let (token,): (String,) = sqlx::query_as("SELECT share_token FROM users WHERE id = 2")
        .fetch_one(&app.db)
        .await
        .unwrap();
    for path in ["/brands/1", "/flavors/1", "/mixes/1"] {
        let page = app.get("", &format!("/u/{token}{path}")).await;
        assert_eq!(page.status, StatusCode::SEE_OTHER, "{path}");
    }
    // 他人の台帳IDを指定しても、持ち主の台帳が開く。
    let page = app
        .get("", &format!("/u/{token}/flavors?ledger_id=1"))
        .await;
    assert!(page.body.contains("該当するフレーバー: 0件"));
}

#[tokio::test]
async fn private_mix_is_hidden_from_share_url_visitors() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    assert!(app.get("", &url).await.body.contains("Night"));

    app.post(&owner, "/mixes/1/visibility", "is_public=").await;
    for path in ["", "/mixes", "/flavors/1", "/stats"] {
        let page = app.get("", &format!("{url}{path}")).await.body;
        assert!(!page.contains("Night"), "{path}");
    }
    let page = app.get("", &format!("{url}/mixes/1")).await;
    assert_eq!(page.status, StatusCode::SEE_OTHER);

    app.post(&owner, "/mixes/1/visibility", "is_public=1").await;
    let page = app.get("", &format!("{url}/mixes/1")).await;
    assert_eq!(page.status, StatusCode::OK);
}

#[tokio::test]
async fn invited_members_can_edit_until_removed() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    sqlx::query("INSERT INTO ledgers (id, owner_user_id, name) VALUES (9, 1, 'Secret')")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO brands (id, owner_user_id, ledger_id, name) VALUES (9, 1, 9, 'Hidden')",
    )
    .execute(&app.db)
    .await
    .unwrap();

    // 持ち主以外は発行できない。
    app.post(&guest, "/ledgers/1/invite", "").await;
    let token = || async {
        sqlx::query_as::<_, (Option<String>,)>("SELECT invite_token FROM ledgers WHERE id = 1")
            .fetch_one(&app.db)
            .await
            .unwrap()
            .0
    };
    assert_eq!(token().await, None);
    app.post(&owner, "/ledgers/1/invite", "").await;
    let invite = format!("/invite/{}", token().await.unwrap());

    // 開いただけでは参加しない。
    let page = app.get(&guest, &invite).await.body;
    assert!(page.contains("マイコレクション") && page.contains("owner"));
    assert_eq!(app.get(&guest, "/brands/1").await.location, "/brands");
    assert_eq!(app.post(&guest, &invite, "").await.location, "/");

    // 参加すると、持ち主と同じように編集できる。登録したものは持ち主の台帳に入る。
    assert!(app.get(&guest, "/flavors").await.body.contains("Mint"));
    let fields = [
        ("name", "Lemon"),
        ("new_brand_name", "B"),
        ("flavor_kind", "blonde"),
    ];
    let page = app.post_multipart(&guest, "/flavors", &fields).await;
    assert_eq!(page.location, "/flavors/3", "{}", page.body);
    app.post(&guest, "/flavors/1/remaining", "percent=40").await;
    assert_eq!(app.stock().await, [40.0, 100.0, 100.0]);
    let (owner_id, ledger_id): (i64, i64) =
        sqlx::query_as("SELECT owner_user_id, ledger_id FROM flavors WHERE id = 3")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!((owner_id, ledger_id), (1, 1));

    // 招待されていない台帳や、台帳そのものの管理はできない。
    assert_eq!(app.get(&guest, "/brands/9").await.location, "/brands");
    let fields = [("name", "X"), ("brand_id", "9"), ("flavor_kind", "dark")];
    let page = app.post_multipart(&guest, "/flavors", &fields).await;
    assert!(page.body.contains("選択したブランドが見つかりません"));
    app.post(&guest, "/ledgers/1/rename", "name=Mine").await;
    app.post(&guest, "/ledgers/1/delete", "").await;
    app.post(&guest, "/ledgers/1/invite", "").await;
    assert_eq!(format!("/invite/{}", token().await.unwrap()), invite);
    let page = app.get(&guest, "/ledgers").await.body;
    assert!(page.contains("owner さんの台帳") && !page.contains(&invite));
    assert_eq!(app.count("ledgers").await, 3);

    // 招待を止めても参加済みの人は残り、外すと自分の台帳に戻る。
    app.post(&owner, "/ledgers/1/invite/stop", "").await;
    assert_eq!(app.get(&guest, &invite).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get(&guest, "/brands/1").await.status, StatusCode::OK);
    app.post(&guest, "/ledgers/1/members/2/remove", "").await;
    assert_eq!(app.count("ledger_members").await, 1);
    app.post(&owner, "/ledgers/1/members/2/remove", "").await;
    assert_eq!(app.get(&guest, "/brands/1").await.location, "/brands");
    assert!(!app.get(&guest, "/flavors").await.body.contains("Mint"));
    app.post(&guest, "/flavors/1/remaining", "percent=0").await;
    assert_eq!(app.stock().await[0], 40.0);
}

#[tokio::test]
async fn invite_continues_after_registration() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.post(&owner, "/ledgers/1/invite", "").await;
    let (token,): (String,) = sqlx::query_as("SELECT invite_token FROM ledgers WHERE id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    let invite = format!("/invite/{token}");
    let page = app.get("", &invite).await;
    assert_eq!(page.location, "/login");
    let form = "username=new&display_name=new&password=password1&password_confirm=password1";
    let page = app.post(&page.cookie.unwrap(), "/register", form).await;
    assert_eq!(page.location, invite);
    let guest = page.cookie.unwrap();
    app.post(&guest, &invite, "").await;
    assert_eq!(app.count("ledger_members").await, 1);
    app.post(&guest, "/ledgers/1/leave", "").await;
    assert_eq!(app.count("ledger_members").await, 0);
}

#[tokio::test]
async fn uploaded_images_follow_the_viewing_permission() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.post(&owner, "/brands/from-template", "slug=azure")
        .await;
    let (logo,): (String,) = sqlx::query_as("SELECT logo_image_path FROM brands WHERE id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    let uri = format!("/uploads/{logo}");
    assert_eq!(app.get(&owner, &uri).await.status, StatusCode::OK);
    assert_eq!(app.get(&guest, &uri).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get("", &uri).await.status, StatusCode::NOT_FOUND);
    let outside = app.get(&owner, "/uploads/..%2F..%2FCargo.toml").await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND);

    app.post(&owner, "/profile/share", "").await;
    let shared = format!("/u/{}{uri}", app.share_token().await);
    assert_eq!(app.get("", &shared).await.status, StatusCode::OK);
    app.post(&owner, "/profile/share/stop", "").await;
    assert_eq!(app.get("", &shared).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_unused_images_are_removed() {
    let app = App::new().await;
    app.register("owner").await;
    let dir = std::env::temp_dir().join(format!("shisha-cleanup-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("flavors")).unwrap();
    let name = || format!("flavors/{}.jpg", uuid::Uuid::new_v4());
    let (used, unused, foreign) = (name(), name(), "flavors/memo.jpg".to_string());
    for file in [&used, &unused, &foreign] {
        std::fs::write(dir.join(file), "x").unwrap();
    }
    sqlx::raw_sql("INSERT INTO brands (id, owner_user_id, ledger_id, name) VALUES (1, 1, 1, 'B')")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO flavors (owner_user_id, ledger_id, brand_id, name, flavor_kind, box_image_path)
         VALUES (1, 1, 1, 'Mint', 'dark', ?)",
    )
    .bind(&used)
    .execute(&app.db)
    .await
    .unwrap();

    let remove = |seconds| {
        let (db, dir) = (app.db.clone(), dir.to_string_lossy().into_owned());
        async move {
            let age = std::time::Duration::from_secs(seconds);
            crate::image_upload::remove_unused(&db, &dir, age)
                .await
                .unwrap()
        }
    };
    // 保存した直後のものは残す。
    assert_eq!(remove(3600).await, 0);
    assert_eq!(remove(0).await, 1);
    assert!(dir.join(&used).is_file() && dir.join(&foreign).is_file());
    assert!(!dir.join(&unused).exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn flavor_deletion_is_refused_while_used_in_a_mix() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    let (tag,): (i64,) = sqlx::query_as("SELECT MIN(id) FROM taste_categories")
        .fetch_one(&app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO flavor_taste_categories VALUES (1, ?)")
        .bind(tag)
        .execute(&app.db)
        .await
        .unwrap();

    let page = app.post(&owner, "/flavors/1/delete", "").await;
    assert_eq!(page.location, "/flavors/1/edit#delete");
    let page = app.get(&owner, "/flavors/1/edit").await.body;
    assert!(page.contains("削除できません") && page.contains("Night"));
    assert_eq!(app.count("flavor_taste_categories").await, 1);

    app.post(&owner, "/mixes/1/delete", "").await;
    let page = app.post(&owner, "/flavors/1/delete", "").await;
    assert_eq!(page.location, "/flavors");
    assert_eq!(app.count("flavors").await, 1);
    assert_eq!(app.count("flavor_taste_categories").await, 0);
}

#[tokio::test]
async fn failed_edits_are_reported_with_the_input_kept() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    app.post(&owner, "/brands/from-template", "slug=azure")
        .await;

    let fields = [("name", "B"), ("region", "Mars")];
    let page = app.post_multipart(&owner, "/brands/2/edit", &fields).await;
    assert!(page.body.contains("既に登録されています") && page.body.contains("value=\"Mars\""));
    let fields = [("name", "Grape"), ("flavor_kind", "dark")];
    let page = app.post_multipart(&owner, "/flavors/1/edit", &fields).await;
    assert!(page.body.contains("同名のフレーバー"));
    let (name,): (String,) = sqlx::query_as("SELECT name FROM flavors WHERE id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(name, "Mint");
    let (first, second): (i64, i64) =
        sqlx::query_as("SELECT MIN(id), MIN(id) + 1 FROM taste_categories")
            .fetch_one(&app.db)
            .await
            .unwrap();
    let (other,): (String,) = sqlx::query_as("SELECT name FROM taste_categories WHERE id = ?")
        .bind(second)
        .fetch_one(&app.db)
        .await
        .unwrap();
    let uri = format!("/taste-categories/{first}/rename");
    let form = format!("name={}", urlencoding::encode(&other));
    let page = app.post(&owner, &uri, &form).await.body;
    assert!(page.contains("同名の系統"));

    // DBが壊れているときは、成功したように見せない。
    sqlx::query("ALTER TABLE flavor_ratings RENAME TO broken")
        .execute(&app.db)
        .await
        .unwrap();
    let page = app.post(&owner, "/flavors/1/rating", "rating=5").await;
    assert_eq!(page.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(page.body.contains("保存されていません"));
}

#[tokio::test]
async fn statistics_count_kinds_and_tastes() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    assert!(app.get(&owner, "/stats").await.body.contains("登録すると"));
    app.seed_mix(&owner).await;
    sqlx::raw_sql(
        "INSERT INTO flavor_taste_categories
         SELECT 1, id FROM taste_categories WHERE name IN ('柑橘', '清涼感');
         UPDATE flavors SET remaining_percent = 10 WHERE id = 1;",
    )
    .execute(&app.db)
    .await
    .unwrap();
    app.post(&owner, "/mixes/1/consume", "").await;
    let page = app.get(&owner, "/stats").await.body;
    for expected in [
        "ダーク: 2種類（100%）",
        "ブロンド: 0種類（0%）",
        "柑橘: 1種類（50%）",
        "未設定: 1種類（50%）",
        "B: 2種類（100%）",
        "これまでの合計 1回",
        "href=\"/flavors?kind=dark\"",
    ] {
        assert!(page.contains(expected), "{expected}");
    }
}

#[tokio::test]
async fn admins_can_be_added_and_the_last_one_is_kept() {
    let app = App::new().await;
    let admin = app.register("admin").await;
    let member = app.register("member").await;
    let admins = || async {
        let row: (i64,) = sqlx::query_as("SELECT SUM(is_admin * id) FROM users")
            .fetch_one(&app.db)
            .await
            .unwrap();
        row.0
    };
    app.post(&member, "/admin/users/2/grant", "").await;
    app.post(&member, "/admin/users/1/revoke", "").await;
    app.post(&admin, "/admin/users/1/revoke", "").await;
    assert_eq!(admins().await, 1);
    let page = app.get(&admin, "/users").await.body;
    assert!(page.contains("最後の管理者") && page.contains("/admin/users/2/grant"));

    app.post(&admin, "/admin/users/2/grant", "").await;
    assert_eq!(admins().await, 3);
    app.post(&member, "/admin/users/1/revoke", "").await;
    assert_eq!(admins().await, 2);
    assert_eq!(app.get(&admin, "/users").await.location, "/");
}

#[tokio::test]
async fn repeated_registrations_are_limited() {
    let app = App::new().await;
    for i in 0..5 {
        app.register(&format!("user{i}")).await;
    }
    let form = "username=more&display_name=more&password=password1&password_confirm=password1";
    let page = app.post("", "/register", form).await;
    assert_eq!(page.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(app.count("users").await, 5);
}

#[tokio::test]
async fn user_list_and_admin_are_admin_only() {
    let app = App::new().await;
    let admin = app.register("admin").await; // 最初のユーザーが管理者になる
    let member = app.register("member").await;
    app.post(&member, "/requests", "body=dark+mode+please")
        .await;

    for uri in ["/users", "/admin"] {
        assert_eq!(app.get(&admin, uri).await.status, StatusCode::OK);
        assert_eq!(app.get(&member, uri).await.location, "/");
    }
    assert!(app
        .get(&admin, "/admin")
        .await
        .body
        .contains("dark mode please"));

    app.post(&member, "/admin/changelog", "title=evil").await;
    app.post(&admin, "/admin/changelog", "title=release").await;
    let home = app.get(&member, "/").await.body;
    assert!(home.contains("release") && !home.contains("evil"));
}

#[tokio::test]
async fn making_a_mix_can_be_repeated_and_undone() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;

    app.post(&owner, "/mixes/1/consume", "made_on=2026-12-01")
        .await;
    app.post(&owner, "/mixes/1/consume", "made_on=2026-12-02")
        .await;
    assert_eq!(app.stock().await, [80.0, 60.0]);
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("2026-12-01") && page.contains("2026-12-02"));

    app.post(&owner, "/mixes/1/makes/1/undo", "").await;
    app.post(&owner, "/mixes/1/makes/1/undo", "").await; // 二重に押しても戻しすぎない
    assert_eq!(app.stock().await, [90.0, 80.0]);

    // 在庫が足りない場合は0で止まり、取り消すと実際に減った分だけ戻る。
    sqlx::query("UPDATE flavors SET remaining_percent = 5")
        .execute(&app.db)
        .await
        .unwrap();
    app.post(&owner, "/mixes/1/consume", "").await;
    assert_eq!(app.stock().await, [0.0, 0.0]);
    app.post(&owner, "/mixes/1/makes/3/undo", "").await;
    assert_eq!(app.stock().await, [5.0, 5.0]);
}

#[tokio::test]
async fn mixes_can_be_edited_and_deleted() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;

    let edited = [
        ("name", "Day"),
        ("flavor_ids", "2"),
        ("ratio_2", "100"),
        ("is_private", "1"),
    ];
    let page = app.post_multipart(&owner, "/mixes/1/edit", &edited).await;
    assert_eq!(page.location, "/mixes/1", "{}", page.body);
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("Day") && page.contains("Grape") && !page.contains("Mint"));
    assert!(page.contains("非公開（この台帳を編集できる人だけに表示されます）"));

    // 不正な入力ではフォームが入力値つきで戻り、保存済みの内容は変わらない。
    for bad in ["0", "101", "NaN", "abc"] {
        let fields = [("name", "Bad"), ("flavor_ids", "2"), ("ratio_2", bad)];
        let page = app.post_multipart(&owner, "/mixes/1/edit", &fields).await;
        assert_eq!(page.status, StatusCode::OK, "{bad}");
        assert!(page.body.contains("value=\"Bad\""), "{bad}");
    }
    let foreign = [("name", "Bad"), ("flavor_ids", "999")];
    app.post_multipart(&owner, "/mixes/1/edit", &foreign).await;
    let page = app.get(&owner, "/mixes/1").await.body;
    assert!(page.contains("Day") && page.contains("Grape"));

    app.post(&owner, "/mixes/1/delete", "").await;
    assert_eq!(app.get(&owner, "/mixes/1").await.location, "/mixes");
}

#[tokio::test]
async fn famous_brand_is_registered_once_from_template() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    assert!(app
        .get(&owner, "/brands")
        .await
        .body
        .contains("value=\"al-fakher\""));

    for _ in 0..2 {
        let page = app
            .post(&owner, "/brands/from-template", "slug=al-fakher")
            .await;
        assert_eq!(page.location, "/brands/1");
    }
    assert!(app
        .get(&owner, "/brands/1")
        .await
        .body
        .contains("アルファーヘル"));
    assert!(!app
        .get(&owner, "/brands")
        .await
        .body
        .contains("value=\"al-fakher\""));
    // 同梱ロゴがアップロード領域へコピーされ、実際に配信される。
    let (logo,): (String,) = sqlx::query_as("SELECT logo_image_path FROM brands WHERE id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    let image = app.get(&owner, &format!("/uploads/{logo}")).await;
    assert_eq!(image.status, StatusCode::OK);
}

#[tokio::test]
async fn empty_filters_do_not_break_lists() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    for uri in [
        "/inventory?q=&kind=dark&brand_id=",
        "/flavors?q=&kind=&taste_category_id=&brand_id=",
        "/mixes?q=&brand_id=&kind=",
    ] {
        assert_eq!(app.get(&owner, uri).await.status, StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn lists_show_the_number_of_matches() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    for (uri, expected) in [
        ("/flavors", "該当するフレーバー: 2件"),
        ("/flavors?q=Mint", "該当するフレーバー: 1件"),
        ("/flavors?q=zzz", "該当するフレーバー: 0件"),
        ("/inventory?q=Grape", "該当するフレーバー: 1件"),
        ("/mixes?q=Night", "該当するミックス: 1件"),
        ("/mixes?q=zzz", "該当するミックス: 0件"),
        (
            "/brands",
            "登録済みのブランド: 1件 / 未登録の有名ブランド: 34件",
        ),
        (
            "/brands?q=Fakher",
            "登録済みのブランド: 0件 / 未登録の有名ブランド: 1件",
        ),
    ] {
        let page = app.get(&owner, uri).await.body;
        assert!(page.contains(expected), "{uri}");
    }
}

#[tokio::test]
async fn repeated_login_failures_are_blocked() {
    let app = App::new().await;
    app.register("owner").await;
    let login = |password: &'static str| {
        let app = &app;
        async move {
            let form = format!("username=owner&password={password}");
            app.post("", "/login", &form).await
        }
    };
    // 成功すると失敗回数は消える。
    for _ in 0..4 {
        assert_eq!(login("wrong").await.status, StatusCode::OK);
    }
    assert_eq!(login("password1").await.location, "/");
    for _ in 0..5 {
        assert_eq!(login("wrong").await.status, StatusCode::OK);
    }
    // 停止中は正しいパスワードでも入れない。
    let blocked = login("password1").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.body.contains("一時的に停止しています"));
}

#[tokio::test]
async fn flavor_capacity_can_be_set_on_registration() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let form = app.get(&owner, "/flavors/new").await.body;
    for grams in [50, 100, 200] {
        assert!(form.contains(&format!("data-capacity-preset=\"{grams}\"")));
    }
    let create = |name: &'static str, grams: &'static str| {
        let (app, owner) = (&app, &owner);
        async move {
            let fields = [
                ("name", name),
                ("new_brand_name", "B"),
                ("flavor_kind", "dark"),
                ("capacity_grams", grams),
            ];
            app.post_multipart(owner, "/flavors", &fields).await
        }
    };
    assert_eq!(create("Mint", "250").await.location, "/flavors/1");
    let page = app.get(&owner, "/flavors/1").await.body;
    assert!(page.contains("250g / 250g"));
    assert_eq!(create("Grape", "").await.location, "/flavors/2");
    // 不正な値では登録せず、入力した内容を残したままエラーを出す。
    for bad in ["0", "-5", "NaN", "abc"] {
        let page = create("Lemon", bad).await;
        assert_eq!(page.status, StatusCode::OK, "{bad}");
        assert!(page.body.contains("内容量は0より大きい数字"), "{bad}");
        assert!(page.body.contains("value=\"Lemon\""), "{bad}");
    }
}

/// 認可コードをそのままユーザーIDとして返す、Googleの代わりのサーバー。
async fn fake_google() -> crate::google::GoogleConfig {
    use axum::routing::{get, post};
    use axum::{http::HeaderMap, Form, Json};
    use std::collections::HashMap;
    let router = Router::new()
        .route(
            "/token",
            post(|Form(form): Form<HashMap<String, String>>| async move {
                assert_eq!(form["client_secret"], "secret");
                assert_eq!(
                    form["redirect_uri"],
                    "https://app.test/auth/google/callback"
                );
                assert_eq!(form["code_verifier"].len(), 64);
                Json(HashMap::from([("access_token", form["code"].clone())]))
            }),
        )
        .route(
            "/userinfo",
            get(|headers: HeaderMap| async move {
                let token = headers["authorization"].to_str().unwrap().to_string();
                let sub = token.trim_start_matches("Bearer ").to_string();
                Json(HashMap::from([("sub", sub), ("name", "Taro".to_string())]))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    crate::google::GoogleConfig {
        client_id: "id".to_string(),
        client_secret: "secret".to_string(),
        public_url: "https://app.test".to_string(),
        token_url: format!("{base}/token"),
        userinfo_url: format!("{base}/userinfo"),
    }
}

/// Googleの画面から戻ってくるURLを作る。`start`は/auth/googleか連携ボタンの応答。
fn google_callback(start: &Page, sub: &str) -> String {
    assert!(start
        .location
        .starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    let state = start.location.split("&state=").nth(1).unwrap();
    let state = state.split('&').next().unwrap();
    format!("/auth/google/callback?code={sub}&state={state}")
}

#[tokio::test]
async fn google_login_is_hidden_until_configured() {
    let app = App::new().await;
    assert!(!app.get("", "/login").await.body.contains("/auth/google"));
    assert_eq!(app.get("", "/auth/google").await.location, "/login");
    let callback = app.get("", "/auth/google/callback?code=a&state=b").await;
    assert_eq!(callback.location, "/login");
    let owner = app.register("owner").await;
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(!page.contains("/profile/google"));
}

#[tokio::test]
async fn new_google_user_registers_once_and_logs_in_again() {
    let app = App::with_google(Some(fake_google().await)).await;
    assert!(app.get("", "/login").await.body.contains("/auth/google"));

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    // stateが違うものと、別のブラウザで開いたものは受け付けない。
    let url = google_callback(&start, "g1");
    assert_eq!(app.get("", &url).await.status, StatusCode::OK);
    let start = app.get(&cookie, "/auth/google").await;
    let forged = "/auth/google/callback?code=g1&state=forged";
    assert_eq!(app.get(&cookie, forged).await.status, StatusCode::OK);
    // 失敗した時点で使い切りになる。
    let url = google_callback(&start, "g1");
    assert_eq!(app.get(&cookie, &url).await.status, StatusCode::OK);

    let start = app.get(&cookie, "/auth/google").await;
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/auth/google/register");
    let form = app.get(&cookie, &page.location).await.body;
    assert!(form.contains("value=\"Taro\""));
    let page = app
        .post(&cookie, "/auth/google/register", "display_name=Taro")
        .await;
    assert_eq!(page.location, "/");
    let user = page.cookie.unwrap();
    assert_ne!(user, cookie, "セッションIDは作り直す");
    assert_eq!(app.get(&user, "/").await.status, StatusCode::OK);

    // パスワードがないので解除できず、空のパスワードでも入れない。
    app.post(&user, "/profile/google/unlink", "").await;
    let (username, sub): (String, Option<String>) =
        sqlx::query_as("SELECT username, google_sub FROM users")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(sub.as_deref(), Some("g1"));
    let form = format!("username={username}&password=");
    assert_eq!(app.post("", "/login", &form).await.status, StatusCode::OK);

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/");
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn existing_user_can_link_and_unlink_google() {
    let app = App::with_google(Some(fake_google().await)).await;
    let owner = app.register("owner").await;
    let other = app.register("other").await;

    let start = app.post(&owner, "/profile/google/link", "").await;
    let page = app.get(&owner, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/profile/edit");
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(page.contains("連携を解除する"));

    // 同じGoogleアカウントを別のユーザーには連携できない。
    let start = app.post(&other, "/profile/google/link", "").await;
    let page = app.get(&other, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/profile/edit?google=in_use");
    let page = app.get(&other, &page.location).await.body;
    assert!(page.contains("連携済みです") && page.contains("Googleと連携する"));

    let start = app.get("", "/auth/google").await;
    let cookie = start.cookie.clone().unwrap();
    let page = app.get(&cookie, &google_callback(&start, "g1")).await;
    assert_eq!(page.location, "/");
    let profile = app.get(&page.cookie.unwrap(), "/users/1").await;
    assert_eq!(profile.status, StatusCode::OK);

    app.post(&owner, "/profile/google/unlink", "").await;
    let page = app.get(&owner, "/profile/edit").await.body;
    assert!(page.contains("Googleと連携する"));
}

#[tokio::test]
async fn image_is_optional_and_the_name_is_shown_instead() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    // 画像を選ばずに送信したときに、ブラウザが実際に送る形。
    let post = |uri: &'static str, fields: &'static str, file: &'static str| {
        let body = format!(
            "{fields}--X\r\nContent-Disposition: form-data; name=\"{file}\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n--X--\r\n"
        );
        let request = Request::post(uri)
            .header(header::COOKIE, &owner)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X")
            .body(Body::from(body))
            .unwrap();
        app.send(request)
    };
    let brand = "--X\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nNoLogo\r\n";
    let page = post("/brands", brand, "logo").await;
    assert_eq!(page.location, "/brands/1", "{}", page.body);
    let flavor = "--X\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nMint\r\n--X\r\nContent-Disposition: form-data; name=\"brand_id\"\r\n\r\n1\r\n--X\r\nContent-Disposition: form-data; name=\"flavor_kind\"\r\n\r\ndark\r\n";
    let page = post("/flavors", flavor, "box_image").await;
    assert_eq!(page.location, "/flavors/1", "{}", page.body);

    let mix = [("name", "Night"), ("flavor_ids", "1")];
    app.post_multipart(&owner, "/mixes", &mix).await;
    for (uri, expected) in [
        ("/brands/1", "detail-image--placeholder\">NoLogo<"),
        ("/flavors", "card-image--placeholder\">Mint<"),
        ("/flavors/1", "detail-image--placeholder\">Mint<"),
        ("/mixes", "mix-thumb--placeholder\">Mint<"),
    ] {
        let body = app.get(&owner, uri).await.body;
        assert!(body.contains(expected), "{uri}");
    }
}

#[tokio::test]
async fn logos_added_later_are_filled_unless_removed() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    // 同梱ロゴを追加する前に登録したブランドを再現する。
    sqlx::query(
        "INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (1, 1, 'azure'), (1, 1, 'Alfakhama'), (1, 1, 'Unknown')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    let logos = || async {
        sqlx::query_as::<_, (Option<String>,)>("SELECT logo_image_path FROM brands ORDER BY id")
            .fetch_all(&app.db)
            .await
            .unwrap()
            .into_iter()
            .map(|(path,)| path.is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(logos().await, [true, true, false]);

    let removed = [("name", "azure"), ("remove_logo", "1")];
    app.post_multipart(&owner, "/brands/1/edit", &removed).await;
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    assert_eq!(logos().await, [false, true, false]);
}

#[tokio::test]
async fn misspelled_brands_are_merged_or_renamed() {
    let app = App::new().await;
    app.register("a").await;
    app.register("b").await;
    // a: 正しいブランドもある。b: 誤った綴りだけ。
    let setup = "
        INSERT INTO brands (id, owner_user_id, ledger_id, name, reading) VALUES
            (1, 1, 1, 'Al fakhama', NULL), (2, 1, 1, 'Al Fakhamah', NULL), (3, 1, 1, 'MARAKI', 'マラキ'),
            (4, 2, 2, 'alfakhama', 'アルファカマ'), (5, 2, 2, 'Other', NULL);
        INSERT INTO flavors (id, owner_user_id, ledger_id, brand_id, name, flavor_kind) VALUES
            (1, 1, 1, 1, 'シナモン', 'blonde'), (2, 2, 2, 4, 'Mint', 'blonde');
        INSERT INTO mixes (id, owner_user_id, ledger_id, name) VALUES (1, 1, 1, 'Night');
        INSERT INTO mix_flavors (mix_id, flavor_id) VALUES (1, 1);";
    sqlx::raw_sql(setup).execute(&app.db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0013_fix_brand_spellings.sql"))
        .execute(&app.db)
        .await
        .unwrap();

    let brands: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, reading FROM brands ORDER BY id")
            .fetch_all(&app.db)
            .await
            .unwrap();
    let row = |id, name: &str, reading: Option<&str>| (id, name.into(), reading.map(Into::into));
    assert_eq!(
        brands,
        [
            row(2, "Al Fakhamah", None),
            row(3, "MALAKI", Some("マラキ")),
            row(4, "Al Fakhamah", Some("アルファハマ")),
            row(5, "Other", None),
        ]
    );
    let flavors: Vec<(i64, i64)> = sqlx::query_as("SELECT id, brand_id FROM flavors ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    assert_eq!(flavors, [(1, 2), (2, 4)]);
    let (kept,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mix_flavors WHERE flavor_id = 1")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(kept, 1);
}

#[tokio::test]
async fn brand_deletion_moves_flavors_and_checks_the_owner() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let other = app.register("other").await;
    let setup = "
        INSERT INTO brands (id, owner_user_id, ledger_id, name, primary_kind) VALUES
            (1, 1, 1, 'Old', 'non_nicotine'), (2, 1, 1, 'New', 'dark'), (3, 1, 1, 'Zed', 'blonde'),
            (4, 2, 2, 'Foreign', NULL);
        INSERT INTO flavors (id, owner_user_id, ledger_id, brand_id, name, flavor_kind) VALUES
            (1, 1, 1, 1, 'Mint', 'dark'), (2, 1, 1, 3, 'Mint', 'dark');";
    sqlx::raw_sql(setup).execute(&app.db).await.unwrap();

    // ブロンド → ダーク → ノンニコチンの順に並ぶ。
    let list = app.get(&owner, "/brands").await.body;
    let at = |name: &str| list.find(&format!("<div>{name}</div>")).unwrap();
    assert!(at("Zed") < at("New") && at("New") < at("Old"));

    let delete = |cookie: String, id: i64, move_to: &'static str| {
        let request = Request::post(format!("/brands/{id}/delete"))
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!("move_to={move_to}")))
            .unwrap();
        app.send(request)
    };
    // 拒否: 他人のブランド、移動先なし、他人の移動先、自分自身、同名のフレーバーがある移動先
    for (cookie, id, move_to) in [
        (&owner, 1, ""),
        (&owner, 1, "4"),
        (&owner, 1, "1"),
        (&owner, 1, "3"),
    ] {
        let page = delete(cookie.clone(), id, move_to).await;
        assert!(page.location.contains("delete_error"), "{id} {move_to}");
    }
    let page = delete(other.clone(), 3, "").await;
    assert_eq!(page.location, "/brands");
    assert_eq!(app.count("brands").await, 4);
    let edit = app
        .get(&owner, "/brands/1/edit?delete_error=same_name")
        .await;
    assert!(edit.body.contains("同じ名前のフレーバー"));
    assert!(edit.body.contains("<option value=\"2\">New</option>"));

    assert_eq!(delete(owner.clone(), 1, "2").await.location, "/brands/2");
    let rows: Vec<(i64, i64)> = sqlx::query_as("SELECT id, brand_id FROM flavors ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    assert_eq!(rows, [(1, 2), (2, 3)]);
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(left, 3);
}

#[tokio::test]
async fn every_famous_brand_gets_its_logo_by_name() {
    let app = App::new().await;
    app.register("owner").await;
    let mut names: Vec<&str> = crate::brand_templates::BRAND_TEMPLATES
        .iter()
        .map(|t| t.name)
        .collect();
    names.extend(["alwaha", "golden_layalina"]);
    for name in &names {
        sqlx::query("INSERT INTO brands (owner_user_id, ledger_id, name) VALUES (1, 1, ?)")
            .bind(name)
            .execute(&app.db)
            .await
            .unwrap();
    }
    crate::brand_templates::fill_missing_logos(&app.db, &app.upload_dir).await;
    let missing: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM brands WHERE logo_image_path IS NULL")
            .fetch_all(&app.db)
            .await
            .unwrap();
    assert_eq!(missing, []);
}

#[tokio::test]
async fn only_untouched_descriptions_are_refreshed() {
    let app = App::new().await;
    app.register("owner").await;
    let old = include_str!("old_brand_descriptions.tsv")
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(slug, _)| *slug == "darkside")
        .map(|(_, text)| text.to_string());
    // 名前を変えていても、説明が以前のままなら更新する。
    let texts: Vec<String> = old.chain(["自分で書いた説明".to_string()]).collect();
    assert!(texts.len() > 2);
    for (i, text) in texts.iter().enumerate() {
        sqlx::query(
            "INSERT INTO brands (owner_user_id, ledger_id, name, description) VALUES (1, 1, ?, ?)",
        )
        .bind(format!("Brand {i}"))
        .bind(text)
        .execute(&app.db)
        .await
        .unwrap();
    }
    crate::brand_templates::refresh_descriptions(&app.db).await;
    let after: Vec<(String,)> = sqlx::query_as("SELECT description FROM brands ORDER BY id")
        .fetch_all(&app.db)
        .await
        .unwrap();
    let latest = crate::brand_templates::find("darkside")
        .unwrap()
        .description;
    let (own, refreshed) = after.split_last().unwrap();
    assert_eq!(own.0, "自分で書いた説明");
    assert!(refreshed.iter().all(|(text,)| text == latest));
}

#[tokio::test]
async fn flavor_list_can_be_sorted_both_ways() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    // Mint・Grapeに加えて、別ブランドで系統なしのAppleを登録する。
    sqlx::raw_sql(
        "INSERT INTO brands (id, owner_user_id, ledger_id, name) VALUES (5, 1, 1, 'a-brand');
         INSERT INTO flavors (id, owner_user_id, ledger_id, brand_id, name, flavor_kind, remaining_percent)
         VALUES (5, 1, 1, 5, 'apple', 'blonde', 50);
         UPDATE flavors SET remaining_percent = 10 WHERE name = 'Mint';
         INSERT INTO flavor_taste_categories
         SELECT f.id, t.id FROM flavors f, taste_categories t
         WHERE (f.name = 'Mint' AND t.name = '柑橘') OR (f.name = 'Grape' AND t.name = '清涼感');",
    )
    .execute(&app.db)
    .await
    .unwrap();

    for (sort, expected) in [
        ("", ["apple", "Grape", "Mint"]),
        ("sort=name&dir=desc", ["Mint", "Grape", "apple"]),
        ("sort=brand&dir=asc", ["apple", "Grape", "Mint"]),
        ("sort=brand&dir=desc", ["Grape", "Mint", "apple"]),
        // 系統のないものは、どちらの向きでも最後。
        ("sort=taste&dir=asc", ["Mint", "Grape", "apple"]),
        ("sort=taste&dir=desc", ["Grape", "Mint", "apple"]),
        ("sort=remaining&dir=asc", ["Mint", "apple", "Grape"]),
        ("sort=1;DROP&dir=x", ["apple", "Grape", "Mint"]),
    ] {
        let page = app.get(&owner, &format!("/flavors?{sort}")).await.body;
        let positions = expected.map(|n| page.find(&format!("<div>{n}</div>")).unwrap());
        assert!(positions.is_sorted(), "{sort}: {positions:?}");
    }
    // 絞り込みを保ったまま並び替える。
    let page = app.get(&owner, "/flavors?q=a%26b&kind=dark").await.body;
    assert!(page.contains("q=a%26b") && page.contains("kind=dark"));
}

#[tokio::test]
async fn mixes_can_be_favorited_and_grouped() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    sqlx::raw_sql(
        "INSERT INTO mixes (id, owner_user_id, ledger_id, name, is_public)
         VALUES (2, 1, 1, 'Morning', 1), (3, 1, 1, 'Secret', 0), (4, 2, 2, 'Foreign', 1);",
    )
    .execute(&app.db)
    .await
    .unwrap();
    // 分ける前は、見出し1つに全部出る。
    let page = app.get(&owner, "/mixes").await.body;
    assert_eq!(page.matches("<details class=\"mix-section\"").count(), 1);

    let page = app
        .post(
            &owner,
            "/mixes/2/favorite",
            "favorite=1&redirect_to=%2Fmixes%3Fq%3Dx",
        )
        .await;
    assert_eq!(page.location, "/mixes?q=x");
    let form = "favorite=1&redirect_to=%2F%2Fevil.example";
    let page = app.post(&owner, "/mixes/2/favorite", form).await;
    assert_eq!(page.location, "/mixes/2");
    app.post(&owner, "/mixes/groups", "name=Summer").await;
    let page = app.post(&owner, "/mixes/groups", "name=Summer").await.body;
    assert!(page.contains("同じ名前のグループ"));
    // 別の台帳のミックスは入らない。
    app.post(
        &owner,
        "/mixes/groups/1/mixes",
        "mix_id=1&mix_id=2&mix_id=4",
    )
    .await;
    assert_eq!(app.count("mix_group_items").await, 2);
    // 詳細画面から、新しいグループを作って入れる。
    app.post(&owner, "/mixes/3/groups", "new_group=Hidden")
        .await;
    let page = app.get(&owner, "/mixes/3").await.body;
    assert!(page.contains("/mixes?group=2\">Hidden</a>"));

    let page = app.get(&owner, "/mixes").await.body;
    let positions = ["★ お気に入り", "<summary>Summer", "<summary>Hidden"]
        .map(|t| page.find(t).unwrap_or_else(|| panic!("{t}")));
    assert!(positions.is_sorted());
    assert!(!page.contains("その他のミックス"));

    for (query, expected) in [
        ("group=1", vec!["Morning", "Night"]),
        ("group=favorite", vec!["Morning"]),
        ("group=none", vec![]),
        ("group=99", vec!["Morning", "Night", "Secret"]),
        ("q=summer", vec!["Morning", "Night"]),
        ("q=summer&group=favorite", vec!["Morning"]),
    ] {
        let page = app.get(&owner, &format!("/mixes?{query}")).await.body;
        for name in ["Morning", "Night", "Secret"] {
            let shown = page.contains(&format!("<div>{name}</div>"));
            assert_eq!(shown, expected.contains(&name), "{query} {name}");
        }
    }

    // 共有画面は見るだけ。非公開のミックスしかないグループは、名前も出さない。
    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    let page = app.get("", &format!("{url}/mixes")).await.body;
    assert!(page.contains("Summer") && page.contains("お気に入り"));
    assert!(!page.contains("Hidden") && !page.contains("<form method=\"post\""));
    assert!(!page.contains("/mixes/groups"));
    let page = app.get("", &format!("{url}/mixes?group=2")).await.body;
    assert!(!page.contains("Hidden") && !page.contains("Secret"));

    // 他人は変更できない。
    app.post(&guest, "/mixes/2/favorite", "favorite=").await;
    app.post(&guest, "/mixes/1/groups", "new_group=X").await;
    app.post(&guest, "/mixes/groups/1/rename", "name=X").await;
    app.post(&guest, "/mixes/groups/1/mixes", "").await;
    app.post(&guest, "/mixes/groups/1/delete", "").await;
    assert_eq!(app.count("mix_groups").await, 2);
    assert_eq!(app.count("mix_group_items").await, 3);
    let page = app.get(&owner, "/mixes?group=favorite").await.body;
    assert!(page.contains("<div>Morning</div>") && page.contains("Summer"));

    // グループを消してもミックスは残る。
    app.post(&owner, "/mixes/groups/1/delete", "").await;
    assert_eq!(app.count("mix_group_items").await, 1);
    assert_eq!(app.count("mixes").await, 4);
    app.post(&owner, "/mixes/2/favorite", "favorite=").await;
    let page = app.get(&owner, "/mixes").await.body;
    assert!(!page.contains("★ お気に入り") && page.contains("その他のミックス"));
}

#[tokio::test]
async fn flavors_can_be_marked_and_filtered() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    let fields = [
        ("name", "Rose"),
        ("new_brand_name", "B"),
        ("flavor_kind", "dark"),
    ];
    app.post_multipart(&owner, "/flavors", &fields).await;

    let form = "mark=favorite&redirect_to=%2Fflavors%3Fq%3Dx";
    let page = app.post(&owner, "/flavors/1/mark", form).await;
    assert_eq!(page.location, "/flavors?q=x");
    // 付け替えると、前の目印は外れる。
    app.post(&owner, "/flavors/2/mark", "mark=favorite").await;
    let form = "mark=dislike&redirect_to=%2F%2Fevil.example";
    let page = app.post(&owner, "/flavors/2/mark", form).await;
    assert_eq!(page.location, "/flavors/2");
    // 不正な値と他人の操作は無視する。
    app.post(&owner, "/flavors/1/mark", "mark=bad").await;
    app.post(&guest, "/flavors/1/mark", "mark=").await;

    app.post(&owner, "/profile/share", "").await;
    let shared = format!("/u/{}", app.share_token().await);
    for (query, expected) in [
        ("", vec!["Mint", "Grape", "Rose"]),
        ("mark=favorite", vec!["Mint"]),
        ("mark=dislike", vec!["Grape"]),
        ("mark=none", vec!["Rose"]),
        ("mark=bad", vec!["Mint", "Grape", "Rose"]),
        ("mark=favorite&q=grape", vec![]),
    ] {
        for (cookie, base) in [(owner.as_str(), ""), ("", shared.as_str())] {
            let page = app
                .get(cookie, &format!("{base}/flavors?{query}"))
                .await
                .body;
            for name in ["Mint", "Grape", "Rose"] {
                let shown = page.contains(&format!("<div>{name}</div>"));
                assert_eq!(shown, expected.contains(&name), "{base} {query} {name}");
            }
            assert_eq!(
                page.contains("/mark\""),
                base.is_empty() && !expected.is_empty()
            );
        }
    }
    // 並び替えても目印の絞り込みを保つ。
    let page = app
        .get(&owner, "/flavors?mark=dislike&sort=brand")
        .await
        .body;
    assert!(
        page.contains("mark=dislike&#38;sort=name") || page.contains("mark=dislike&amp;sort=name")
    );

    app.post(&owner, "/flavors/2/mark", "mark=").await;
    let page = app.get(&owner, "/flavors/2").await.body;
    assert!(page.contains("苦手に登録"));
}

#[tokio::test]
async fn mix_cost_uses_own_prices_and_brand_defaults() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let add = |fields: Vec<(&'static str, &'static str)>| {
        let (app, owner) = (&app, &owner);
        async move { app.post_multipart(owner, "/flavors", &fields).await }
    };
    // 有名ブランドは、値段を入れなくても標準価格(50g 1,750円)から計算する。
    let base = [("new_brand_name", "Dozaj"), ("flavor_kind", "blonde")];
    let page = add([&base[..], &[("name", "Mint")]].concat()).await;
    assert_eq!(page.location, "/flavors/1");
    let own = [
        ("name", "Grape"),
        ("capacity_grams", "100"),
        ("price_yen", "2000"),
    ];
    add([&base[..], &own].concat()).await;
    let page = add([&base[..], &[("name", "X"), ("price_yen", "2000")]].concat()).await;
    assert!(page.body.contains("内容量も入力してください"));
    let page = app.get(&owner, "/flavors/1").await.body;
    assert!(page.contains("35.0円") && page.contains("50g 1,750円"));
    let page = app.get(&owner, "/flavors/2").await.body;
    assert!(page.contains("20.0円") && page.contains("100g 2,000円で購入"));

    // 4g × 35円 + 6g × 20円 = 260円
    let mix = [
        ("name", "Night"),
        ("flavor_ids", "1"),
        ("flavor_ids", "2"),
        ("grams_1", "4"),
        ("grams_2", "6"),
    ];
    app.post_multipart(&owner, "/mixes", &mix).await;
    // 割合だけなら15gとして、7.5g × 35円 + 7.5g × 20円 = 412.5円
    let ratio = [
        ("name", "Ratio"),
        ("flavor_ids", "1"),
        ("flavor_ids", "2"),
        ("ratio_1", "50"),
        ("ratio_2", "50"),
    ];
    app.post_multipart(&owner, "/mixes", &ratio).await;
    let page = app.get(&owner, "/mixes/1").await.body;
    for expected in ["約260円", "140円", "120円"] {
        assert!(page.contains(expected), "{expected}");
    }
    assert!(app.get(&owner, "/mixes/2").await.body.contains("合計15g"));
    assert!(app
        .get(&owner, "/mixes")
        .await
        .body
        .contains("原価: 約260円"));
    assert!(app
        .get(&owner, "/mixes/new")
        .await
        .body
        .contains("data-unit=\"35\""));

    // 標準価格はブランドごとに変えられる。空にすると既定値に戻る。
    let edit = |grams: &'static str, yen: &'static str| {
        let (app, owner) = (&app, &owner);
        async move {
            let fields = [
                ("name", "Dozaj"),
                ("price_grams", grams),
                ("price_yen", yen),
            ];
            app.post_multipart(owner, "/brands/1/edit", &fields).await
        }
    };
    assert!(edit("50", "").await.body.contains("内容量と値段の両方"));
    assert_eq!(edit("50", "1000").await.location, "/brands/1");
    assert!(app.get(&owner, "/mixes/1").await.body.contains("約200円"));
    edit("", "").await;
    assert_eq!(app.count("brand_prices").await, 0);
    assert!(app.get(&owner, "/mixes/1").await.body.contains("約260円"));

    // 原価は共有画面に出さない。
    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}", app.share_token().await);
    for path in ["/mixes", "/mixes/1", "/flavors/2", "/brands/1"] {
        let page = app.get("", &format!("{url}{path}")).await;
        assert_eq!(page.status, StatusCode::OK, "{path}");
        for secret in ["原価", "単価", "標準価格"] {
            assert!(!page.body.contains(secret), "{path} {secret}");
        }
    }
}

#[tokio::test]
async fn price_tables_are_shown_to_editors() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.post(&owner, "/brands/from-template", "slug=azure")
        .await;
    let fields = [
        ("name", "Mint"),
        ("brand_id", "1"),
        ("flavor_kind", "blonde"),
    ];
    app.post_multipart(&owner, "/flavors", &fields).await;
    let page = app.get(&owner, "/inventory").await.body;
    for expected in ["約40.0円", "約1,200円", "<td>4,000円</td>"] {
        assert!(page.contains(expected), "{expected}");
    }
    let page = app.get(&owner, "/admin").await.body;
    assert!(page.contains("DARKSIDE") && page.contains("<td>4,400円</td>"));

    app.post(&owner, "/profile/share", "").await;
    let url = format!("/u/{}/inventory", app.share_token().await);
    let page = app.get("", &url).await.body;
    assert!(page.contains("Mint") && !page.contains("1gあたり") && !page.contains("定価"));
}

#[tokio::test]
async fn brand_sort_shows_brand_headings() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    let fields = [
        ("name", "Aaa"),
        ("new_brand_name", "Zed"),
        ("flavor_kind", "dark"),
    ];
    app.post_multipart(&owner, "/flavors", &fields).await;
    let page = app.get(&owner, "/flavors?sort=brand").await.body;
    let at = |text: &str| page.find(text).unwrap_or_else(|| panic!("{text}"));
    let headings = [
        at("brand-divider\">B "),
        at("<div>Mint</div>"),
        at("brand-divider\">Zed "),
        at("<div>Aaa</div>"),
    ];
    assert!(headings.is_sorted());
    let page = app.get(&owner, "/flavors").await.body;
    assert!(!page.contains("brand-divider"));
}

#[tokio::test]
async fn brand_can_be_deleted_with_its_flavors() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    let guest = app.register("guest").await;
    app.seed_mix(&owner).await;
    let fields = [
        ("name", "Keep"),
        ("new_brand_name", "Other"),
        ("flavor_kind", "dark"),
    ];
    app.post_multipart(&owner, "/flavors", &fields).await;
    sqlx::query("INSERT INTO flavor_taste_categories SELECT 1, MIN(id) FROM taste_categories")
        .execute(&app.db)
        .await
        .unwrap();
    let delete = |cookie: String, body: &'static str| {
        let app = &app;
        async move { app.post(&cookie, "/brands/1/delete", body).await.location }
    };

    // ミックスで使っている間は、何も消さない。
    let location = delete(owner.clone(), "with_flavors=1").await;
    assert_eq!(location, "/brands/1/edit?delete_error=in_use");
    assert_eq!(app.count("flavors").await, 3);
    assert_eq!(app.count("flavor_taste_categories").await, 1);
    let page = app.get(&owner, "/brands/1/edit").await.body;
    assert!(page.contains("まとめて削除できません") && page.contains("Night"));

    app.post(&owner, "/mixes/1/delete", "").await;
    delete(guest, "with_flavors=1").await;
    let location = delete(owner.clone(), "").await;
    assert_eq!(location, "/brands/1/edit?delete_error=failed");
    assert_eq!(app.count("flavors").await, 3);

    assert_eq!(delete(owner.clone(), "with_flavors=1").await, "/brands");
    assert_eq!(app.count("brands").await, 1);
    assert_eq!(app.count("flavors").await, 1);
    assert_eq!(app.count("flavor_taste_categories").await, 0);
}

#[tokio::test]
async fn mix_can_have_its_own_image() {
    let app = App::new().await;
    let owner = app.register("owner").await;
    app.seed_mix(&owner).await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let edit = |file: Vec<u8>, extra: &'static str| {
        let mut body = Vec::new();
        for (name, value) in [("name", "Night"), ("flavor_ids", "1"), (extra, "1")] {
            body.extend(
                format!(
                    "--X\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                )
                .into_bytes(),
            );
        }
        let filename = if file.is_empty() { "" } else { "a.png" };
        body.extend(
            format!("--X\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n")
                .into_bytes(),
        );
        body.extend(file);
        body.extend(b"\r\n--X--\r\n");
        let request = Request::post("/mixes/1/edit")
            .header(header::COOKIE, &owner)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=X")
            .body(Body::from(body))
            .unwrap();
        app.send(request)
    };
    let path = || async {
        let (path,): (Option<String>,) = sqlx::query_as("SELECT image_path FROM mixes")
            .fetch_one(&app.db)
            .await
            .unwrap();
        path
    };

    let page = edit(b"broken".to_vec(), "x").await;
    assert!(page.body.contains("画像を読み込めませんでした"));
    assert_eq!(path().await, None);
    assert_eq!(edit(png.into_inner(), "x").await.location, "/mixes/1");
    let saved = path().await.unwrap();
    // 画像を選ばずに保存しても、今の画像は残る。
    edit(Vec::new(), "x").await;
    assert_eq!(path().await.as_ref(), Some(&saved));
    for uri in ["/mixes", "/mixes/1", "/mixes/1/edit"] {
        assert!(app.get(&owner, uri).await.body.contains(&saved), "{uri}");
    }

    // 共有URLでは公開中だけ見える。関係ない人には見せない。
    app.post(&owner, "/profile/share", "").await;
    let shared = format!("/u/{}/uploads/{saved}", app.share_token().await);
    let guest = app.register("guest").await;
    let own = format!("/uploads/{saved}");
    assert_eq!(app.get(&owner, &own).await.status, StatusCode::OK);
    assert_eq!(app.get(&guest, &own).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get("", &shared).await.status, StatusCode::OK);
    edit(Vec::new(), "is_private").await;
    assert_eq!(app.get("", &shared).await.status, StatusCode::NOT_FOUND);

    edit(Vec::new(), "remove_image").await;
    assert_eq!(path().await, None);
}
