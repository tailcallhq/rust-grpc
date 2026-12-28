use super::{news::news_service_client::NewsServiceClient, *};
use tonic::Code;
use tonic_reflection::pb::v1alpha::{
    server_reflection_client::ServerReflectionClient, server_reflection_request::MessageRequest,
    server_reflection_response::MessageResponse, ServerReflectionRequest,
};

#[tokio::test]
async fn grpc_round_trip() -> Result<()> {
    let incoming = TcpIncoming::bind("127.0.0.1:0".parse()?)?;
    let endpoint = format!("http://{}", incoming.local_addr()?);
    let server = tokio::spawn(MyNewsService::new().serve(incoming));
    let channel = tonic::transport::Endpoint::new(endpoint)?.connect().await?;

    // Clients that predate reflection v1 still use the original v1alpha route.
    let mut reflection = ServerReflectionClient::new(channel.clone());
    let request = ServerReflectionRequest {
        message_request: Some(MessageRequest::ListServices(String::new())),
        ..Default::default()
    };
    let mut stream = reflection
        .server_reflection_info(tokio_stream::once(request))
        .await?
        .into_inner();
    let response = stream
        .message()
        .await?
        .expect("missing reflection response");
    let Some(MessageResponse::ListServicesResponse(list)) = response.message_response else {
        panic!("expected a service list");
    };
    assert!(list.service.iter().any(|s| s.name == "news.NewsService"));
    println!("Reflection v1alpha found news.NewsService");

    let mut client = NewsServiceClient::new(channel);
    let initial = client.get_all_news(()).await?.into_inner().news;
    let mut added = client
        .add_news(News {
            title: "Test item".into(),
            ..Default::default()
        })
        .await?
        .into_inner();
    assert!(!initial.iter().any(|n| n.id == added.id));
    let id = NewsId { id: added.id };
    println!(
        "GetAllNews returned {} items, AddNews assigned ID {}",
        initial.len(),
        id.id
    );

    added.title = "Updated".into();
    client.edit_news(added.clone()).await?;
    assert_eq!(client.get_news(id).await?.into_inner(), added);
    let batch = MultipleNewsId {
        ids: vec![NewsId { id: initial[0].id }, id],
    };
    let items = client.get_multiple_news(batch).await?.into_inner().news;
    assert_eq!(items, [initial[0].clone(), added]);
    println!("EditNews, GetNews and GetMultipleNews agreed on the updated item");

    client.delete_news(id).await?;
    let error = client.get_news(id).await.unwrap_err();
    assert_eq!(error.code(), Code::NotFound);
    println!("GetNews after DeleteNews returned {:?}", error.code());
    server.abort();
    Ok(())
}
