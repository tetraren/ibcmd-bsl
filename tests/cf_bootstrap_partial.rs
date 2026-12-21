use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::DeflateDecoder;
use ibcmd_v8::format15;
use std::io::Read;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ibcmd-rs-cf-bootstrap-partial-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_bom(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    fs::write(path, bytes).unwrap();
}

const CFG_UUID: &str = "25ea19e4-7476-430d-8023-72c3c055fff8";
const LANG_UUID: &str = "346ef0ea-cb5f-4784-b031-76a337a46494";
const CAT_UUID: &str = "e8f61b26-9321-4987-a964-40365fd5ad90";
const CAT_REF_TYPE_UUID: &str = "31f42e3f-cdde-4152-90eb-94274974d524";
const DOC_UUID: &str = "fd380d80-0c44-497f-8027-ab02321d4ce5";
const SUBSYS_UUID: &str = "7c6cf2c0-d502-4136-88b0-c1261ac62487";
const ROLE_UUID: &str = "c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f";

fn create_sample_config_tree(root: &Path) {
    write_bom(
        &root.join("Configuration.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
	<Configuration uuid="{CFG_UUID}">
		<InternalInfo>
			<xr:ContainedObject>
				<xr:ClassId>9cd510cd-abfc-11d4-9434-004095e12fc7</xr:ClassId>
				<xr:ObjectId>1afbcc4c-bc45-495a-89f2-fffc2fa464d1</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>9fcd25a0-4822-11d4-9414-008048da11f9</xr:ClassId>
				<xr:ObjectId>d61a603a-8288-4f55-aeff-e75a582e29c0</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>e3687481-0a87-462c-a166-9f34594f9bba</xr:ClassId>
				<xr:ObjectId>70e1ebb4-79e3-40df-aee7-05d1b67677bb</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>9de14907-ec23-4a07-96f0-85521cb6b53b</xr:ClassId>
				<xr:ObjectId>70fdca9d-2987-4ab3-b7f0-9e4b8afc07c8</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>51f2d5d8-ea4d-4064-8892-82951750031e</xr:ClassId>
				<xr:ObjectId>d3d0f804-ef70-4422-a2da-25d42aaaf4fb</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>e68182ea-4237-4383-967f-90c1e3370bc7</xr:ClassId>
				<xr:ObjectId>74aae057-be43-4bec-a6f2-0689a0afcf3e</xr:ObjectId>
			</xr:ContainedObject>
			<xr:ContainedObject>
				<xr:ClassId>fb282519-d103-4dd3-bc12-cb271d631dfc</xr:ClassId>
				<xr:ObjectId>446029ed-921c-4b61-a3f9-95b56a5c0550</xr:ObjectId>
			</xr:ContainedObject>
		</InternalInfo>
		<Properties>
			<Name>ТестКонф</Name>
			<Synonym/>
			<Comment/>
			<NamePrefix/>
			<ConfigurationExtensionCompatibilityMode>Version8_5_1</ConfigurationExtensionCompatibilityMode>
			<DefaultRunMode>ManagedApplication</DefaultRunMode>
			<UsePurposes>
				<v8:Value xsi:type="app:ApplicationUsePurpose">PlatformApplication</v8:Value>
			</UsePurposes>
			<ScriptVariant>Russian</ScriptVariant>
			<DefaultRoles/>
			<Vendor/>
			<Version/>
			<UpdateCatalogAddress/>
			<IncludeHelpInContents>false</IncludeHelpInContents>
			<UseManagedFormInOrdinaryApplication>false</UseManagedFormInOrdinaryApplication>
			<UseOrdinaryFormInManagedApplication>false</UseOrdinaryFormInManagedApplication>
			<AdditionalFullTextSearchDictionaries/>
			<CommonSettingsStorage/>
			<ReportsUserSettingsStorage/>
			<ReportsVariantsStorage/>
			<FormDataSettingsStorage/>
			<DynamicListsUserSettingsStorage/>
			<URLExternalDataStorage/>
			<Content/>
			<DefaultReportForm/>
			<DefaultReportVariantForm/>
			<DefaultReportSettingsForm/>
			<DefaultReportAppearanceTemplate/>
			<DefaultDynamicListSettingsForm/>
			<DefaultSearchForm/>
			<DefaultDataHistoryChangeHistoryForm/>
			<DefaultDataHistoryVersionDataForm/>
			<DefaultDataHistoryVersionDifferencesForm/>
			<DefaultCollaborationSystemUsersChoiceForm/>
			<RequiredMobileApplicationPermissions/>
			<UsedMobileApplicationFunctionalities>
				<app:functionality><app:functionality>Biometrics</app:functionality><app:use>true</app:use></app:functionality>
				<app:functionality><app:functionality>Location</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>BackgroundLocation</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>BluetoothPrinters</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>WiFiPrinters</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Contacts</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Calendars</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>PushNotifications</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>LocalNotifications</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>InAppPurchases</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>PersonalComputerFileExchange</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Ads</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>NumberDialing</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>CallProcessing</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>CallLog</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>AutoSendSMS</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>ReceiveSMS</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>SMSLog</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Camera</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Microphone</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>MusicLibrary</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>PictureAndVideoLibraries</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>AudioPlaybackAndVibration</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>BackgroundAudioPlaybackAndVibration</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>InstallPackages</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>OSBackup</app:functionality><app:use>true</app:use></app:functionality>
				<app:functionality><app:functionality>ApplicationUsageStatistics</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>BarcodeScanning</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>BackgroundAudioRecording</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>AllFilesAccess</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Videoconferences</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>NFC</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>DocumentScanning</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>SpeechToText</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>Geofences</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>IncomingShareRequests</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>AllIncomingShareRequestsTypesProcessing</app:functionality><app:use>false</app:use></app:functionality>
				<app:functionality><app:functionality>TextToSpeech</app:functionality><app:use>false</app:use></app:functionality>
			</UsedMobileApplicationFunctionalities>
			<StandaloneConfigurationRestrictionRoles/>
			<MobileApplicationURLs/>
			<AllowedIncomingShareRequestTypes/>
			<MainClientApplicationWindowInterfaceVariant>NavigationLeft</MainClientApplicationWindowInterfaceVariant>
			<ClientApplicationTheme>Auto</ClientApplicationTheme>
			<MainClientApplicationWindowMode>Normal</MainClientApplicationWindowMode>
			<ClientApplicationWindowsOpenVariant>OpenDataInDialogs</ClientApplicationWindowsOpenVariant>
			<DefaultInterface/>
			<Caption/>
			<ShortCaption/>
			<DefaultStyle/>
			<DefaultLanguage>Language.Русский</DefaultLanguage>
			<BriefInformation/>
			<DetailedInformation/>
			<Copyright/>
			<VendorInformationAddress/>
			<ConfigurationInformationAddress/>
			<DataLockControlMode>Managed</DataLockControlMode>
			<ObjectAutonumerationMode>NotAutoFree</ObjectAutonumerationMode>
			<ModalityUseMode>DontUse</ModalityUseMode>
			<SynchronousPlatformExtensionAndAddInCallUseMode>DontUse</SynchronousPlatformExtensionAndAddInCallUseMode>
			<InterfaceCompatibilityMode>Taxi</InterfaceCompatibilityMode>
			<Version85InterfaceMigrationMode>DontUse</Version85InterfaceMigrationMode>
			<DatabaseTablespacesUseMode>DontUse</DatabaseTablespacesUseMode>
			<CompatibilityMode>Version8_5_1</CompatibilityMode>
			<DefaultConstantsForm/>
		</Properties>
		<ChildObjects>
			<Language>Русский</Language>
			<Subsystem>ОсновнойИнтерфейс</Subsystem>
			<Role>ТестРоль</Role>
			<Catalog>Номенклатура</Catalog>
			<Document>Поступление</Document>
		</ChildObjects>
	</Configuration>
</MetaDataObject>"#
        ),
    );

    write_bom(
        &root.join("Languages/Русский.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
	<Language uuid="{LANG_UUID}">
		<Properties>
			<Name>Русский</Name>
			<Synonym>
				<v8:item>
					<v8:lang>ru</v8:lang>
					<v8:content>Русский</v8:content>
				</v8:item>
			</Synonym>
			<Comment/>
			<LanguageCode>ru</LanguageCode>
		</Properties>
	</Language>
</MetaDataObject>"#
        ),
    );

    write_bom(
        &root.join("Catalogs/Номенклатура.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
	<Catalog uuid="{CAT_UUID}">
		<InternalInfo>
			<xr:GeneratedType name="CatalogObject.Номенклатура" category="Object">
				<xr:TypeId>719844fd-8d63-48ac-8656-7bf8caa3827d</xr:TypeId>
				<xr:ValueId>435998c2-2871-4727-8849-5641fadc7d6b</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="CatalogRef.Номенклатура" category="Ref">
				<xr:TypeId>{CAT_REF_TYPE_UUID}</xr:TypeId>
				<xr:ValueId>77843977-b899-4189-83c3-b5fab2f80bf1</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="CatalogSelection.Номенклатура" category="Selection">
				<xr:TypeId>07de8eb6-096e-4aed-9834-42c969fcc557</xr:TypeId>
				<xr:ValueId>6791e0b0-fe15-4110-aef0-35b5bb4aa096</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="CatalogList.Номенклатура" category="List">
				<xr:TypeId>6cef68d9-ce36-4b8b-9c6d-a42936512d8f</xr:TypeId>
				<xr:ValueId>83d6e21b-7ba8-4ad8-804a-db9e11e13139</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="CatalogManager.Номенклатура" category="Manager">
				<xr:TypeId>2186b9e1-e44a-4239-93ae-725de732149e</xr:TypeId>
				<xr:ValueId>949560c2-a2bf-43c8-b6ab-f1af90a492d0</xr:ValueId>
			</xr:GeneratedType>
		</InternalInfo>
		<Properties>
			<Name>Номенклатура</Name>
			<Synonym/>
			<Comment/>
			<Hierarchical>false</Hierarchical>
			<HierarchyType>HierarchyFoldersAndItems</HierarchyType>
			<LimitLevelCount>false</LimitLevelCount>
			<LevelCount>2</LevelCount>
			<FoldersOnTop>true</FoldersOnTop>
			<UseStandardCommands>true</UseStandardCommands>
			<Owners/>
			<SubordinationUse>ToItems</SubordinationUse>
			<CodeLength>9</CodeLength>
			<DescriptionLength>25</DescriptionLength>
			<CodeType>String</CodeType>
			<CodeAllowedLength>Variable</CodeAllowedLength>
			<CodeSeries>WholeCatalog</CodeSeries>
			<CheckUnique>true</CheckUnique>
			<Autonumbering>true</Autonumbering>
			<DefaultPresentation>AsDescription</DefaultPresentation>
			<Characteristics/>
			<PredefinedDataUpdate>Auto</PredefinedDataUpdate>
			<EditType>InDialog</EditType>
			<QuickChoice>false</QuickChoice>
			<ChoiceMode>BothWays</ChoiceMode>
			<InputByString/>
			<SearchStringModeOnInputByString>Begin</SearchStringModeOnInputByString>
			<FullTextSearchOnInputByString>DontUse</FullTextSearchOnInputByString>
			<ChoiceDataGetModeOnInputByString>Directly</ChoiceDataGetModeOnInputByString>
			<DefaultObjectForm/>
			<DefaultFolderForm/>
			<DefaultListForm/>
			<DefaultChoiceForm/>
			<DefaultFolderChoiceForm/>
			<AuxiliaryObjectForm/>
			<AuxiliaryFolderForm/>
			<AuxiliaryListForm/>
			<AuxiliaryChoiceForm/>
			<AuxiliaryFolderChoiceForm/>
			<IncludeHelpInContents>false</IncludeHelpInContents>
			<BasedOn/>
			<DataLockFields/>
			<DataLockControlMode>Managed</DataLockControlMode>
			<FullTextSearch>Use</FullTextSearch>
			<ObjectPresentation/>
			<ExtendedObjectPresentation/>
			<ListPresentation/>
			<ExtendedListPresentation/>
			<Explanation/>
			<CreateOnInput>Use</CreateOnInput>
			<ChoiceHistoryOnInput>Auto</ChoiceHistoryOnInput>
			<DataHistory>DontUse</DataHistory>
			<UpdateDataHistoryImmediatelyAfterWrite>false</UpdateDataHistoryImmediatelyAfterWrite>
			<ExecuteAfterWriteDataHistoryVersionProcessing>false</ExecuteAfterWriteDataHistoryVersionProcessing>
		</Properties>
		<ChildObjects/>
	</Catalog>
</MetaDataObject>"#
        ),
    );

    write_bom(
        &root.join("Documents/Поступление.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
	<Document uuid="{DOC_UUID}">
		<InternalInfo>
			<xr:GeneratedType name="DocumentObject.Поступление" category="Object">
				<xr:TypeId>b0371cc3-7fa3-4eee-967b-06e069741b3e</xr:TypeId>
				<xr:ValueId>1f7cf384-0212-40b9-bb0b-eb2c3138d0a9</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="DocumentRef.Поступление" category="Ref">
				<xr:TypeId>e190a3a4-8dea-415b-bb31-2b29ebb9731f</xr:TypeId>
				<xr:ValueId>edfe8f40-1f96-4849-a7aa-532d49d2fdbd</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="DocumentSelection.Поступление" category="Selection">
				<xr:TypeId>ae60d45c-3c1e-4d2c-a991-087346b69fcd</xr:TypeId>
				<xr:ValueId>5717345d-34e5-4f19-87e9-cb10b93e7de1</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="DocumentList.Поступление" category="List">
				<xr:TypeId>e28b0910-59e2-4b57-afca-f5a5b117dde8</xr:TypeId>
				<xr:ValueId>acc5c521-978a-479c-aeb1-5905c6de5fd2</xr:ValueId>
			</xr:GeneratedType>
			<xr:GeneratedType name="DocumentManager.Поступление" category="Manager">
				<xr:TypeId>0fc8b6f3-0ffb-454b-802b-6d0cc5fc5a0f</xr:TypeId>
				<xr:ValueId>06f03ae3-7827-4fb5-98b0-b3d937121fb5</xr:ValueId>
			</xr:GeneratedType>
		</InternalInfo>
		<Properties>
			<Name>Поступление</Name>
			<Synonym/>
			<Comment/>
			<UseStandardCommands>true</UseStandardCommands>
			<Numerator/>
			<NumberType>String</NumberType>
			<NumberLength>9</NumberLength>
			<NumberAllowedLength>Variable</NumberAllowedLength>
			<NumberPeriodicity>Nonperiodical</NumberPeriodicity>
			<CheckUnique>true</CheckUnique>
			<Autonumbering>true</Autonumbering>
			<Characteristics/>
			<BasedOn/>
			<InputByString/>
			<CreateOnInput>Use</CreateOnInput>
			<SearchStringModeOnInputByString>Begin</SearchStringModeOnInputByString>
			<FullTextSearchOnInputByString>DontUse</FullTextSearchOnInputByString>
			<ChoiceDataGetModeOnInputByString>Directly</ChoiceDataGetModeOnInputByString>
			<DefaultObjectForm/>
			<DefaultListForm/>
			<DefaultChoiceForm/>
			<AuxiliaryObjectForm/>
			<AuxiliaryListForm/>
			<AuxiliaryChoiceForm/>
			<Posting>Allow</Posting>
			<RealTimePosting>Allow</RealTimePosting>
			<RegisterRecordsDeletion>AutoDeleteOnUnpost</RegisterRecordsDeletion>
			<RegisterRecordsWritingOnPost>WriteSelected</RegisterRecordsWritingOnPost>
			<SequenceFilling>AutoFill</SequenceFilling>
			<RegisterRecords/>
			<PostInPrivilegedMode>true</PostInPrivilegedMode>
			<UnpostInPrivilegedMode>true</UnpostInPrivilegedMode>
			<IncludeHelpInContents>false</IncludeHelpInContents>
			<DataLockFields/>
			<DataLockControlMode>Managed</DataLockControlMode>
			<FullTextSearch>Use</FullTextSearch>
			<ObjectPresentation/>
			<ExtendedObjectPresentation/>
			<ListPresentation/>
			<ExtendedListPresentation/>
			<Explanation/>
			<ChoiceHistoryOnInput>Auto</ChoiceHistoryOnInput>
			<DataHistory>DontUse</DataHistory>
			<UpdateDataHistoryImmediatelyAfterWrite>false</UpdateDataHistoryImmediatelyAfterWrite>
			<ExecuteAfterWriteDataHistoryVersionProcessing>false</ExecuteAfterWriteDataHistoryVersionProcessing>
		</Properties>
		<ChildObjects>
			<Attribute uuid="a3dcfc51-ffef-4ec7-8661-f8ea63790c66">
				<Properties>
					<Name>Номенклатура</Name>
					<Synonym/>
					<Comment/>
					<Type>
						<v8:Type>cfg:CatalogRef.Номенклатура</v8:Type>
					</Type>
					<PasswordMode>false</PasswordMode>
					<Format/>
					<EditFormat/>
					<ToolTip/>
					<MarkNegatives>false</MarkNegatives>
					<Mask/>
					<MultiLine>false</MultiLine>
					<ExtendedEdit>false</ExtendedEdit>
					<MinValue xsi:nil="true"/>
					<MaxValue xsi:nil="true"/>
					<FillFromFillingValue>false</FillFromFillingValue>
					<FillValue xsi:nil="true"/>
					<FillChecking>DontCheck</FillChecking>
					<ChoiceFoldersAndItems>Items</ChoiceFoldersAndItems>
					<ChoiceParameterLinks/>
					<ChoiceParameters/>
					<QuickChoice>Auto</QuickChoice>
					<CreateOnInput>Auto</CreateOnInput>
					<ChoiceForm/>
					<LinkByType/>
					<ChoiceHistoryOnInput>Auto</ChoiceHistoryOnInput>
					<Indexing>DontIndex</Indexing>
					<FullTextSearch>Use</FullTextSearch>
					<DataHistory>Use</DataHistory>
				</Properties>
			</Attribute>
		</ChildObjects>
	</Document>
</MetaDataObject>"#
        ),
    );
    write_bom(
        &root.join("Documents/Поступление/Ext/ManagerModule.bsl"),
        "Процедура Тест()\nКонецПроцедуры\n",
    );

    write_bom(
        &root.join("Subsystems/ОсновнойИнтерфейс.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
	<Subsystem uuid="{SUBSYS_UUID}">
		<Properties>
			<Name>ОсновнойИнтерфейс</Name>
			<Synonym/>
			<Comment/>
			<IncludeHelpInContents>true</IncludeHelpInContents>
			<IncludeInCommandInterface>true</IncludeInCommandInterface>
			<UseOneCommand>false</UseOneCommand>
			<Explanation/>
			<Picture/>
			<Content>
				<xr:Item xsi:type="xr:MDObjectRef">Catalog.Номенклатура</xr:Item>
				<xr:Item xsi:type="xr:MDObjectRef">Document.Поступление</xr:Item>
			</Content>
		</Properties>
		<ChildObjects/>
	</Subsystem>
</MetaDataObject>"#
        ),
    );

    write_bom(
        &root.join("Roles/ТестРоль.xml"),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
	<Role uuid="{ROLE_UUID}">
		<Properties>
			<Name>ТестРоль</Name>
			<Synonym/>
			<Comment/>
		</Properties>
	</Role>
</MetaDataObject>"#
        ),
    );
    write_bom(
        &root.join("Roles/ТестРоль/Ext/Rights.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Rights xmlns="http://v8.1c.ru/8.2/roles" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:type="Rights" version="2.21">
	<setForNewObjects>false</setForNewObjects>
	<setForAttributesByDefault>true</setForAttributesByDefault>
	<independentRightsOfChildObjects>false</independentRightsOfChildObjects>
	<object>
		<name>Catalog.Номенклатура</name>
		<right>
			<name>Read</name>
			<value>true</value>
		</right>
	</object>
</Rights>"#,
    );
}

fn create_sample_extension_tree(root: &Path) {
    write_bom(
        &root.join("Configuration.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.20">
	<Configuration uuid="00000000-0000-0000-0000-000000000014">
		<InternalInfo>
			<xr:ContainedObject><xr:ClassId>9cd510cd-abfc-11d4-9434-004095e12fc7</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-000000000017</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>9fcd25a0-4822-11d4-9414-008048da11f9</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-000000000018</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>e3687481-0a87-462c-a166-9f34594f9bba</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-000000000019</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>9de14907-ec23-4a07-96f0-85521cb6b53b</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-00000000001a</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>51f2d5d8-ea4d-4064-8892-82951750031e</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-00000000001b</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>e68182ea-4237-4383-967f-90c1e3370bc7</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-00000000001c</xr:ObjectId></xr:ContainedObject>
			<xr:ContainedObject><xr:ClassId>fb282519-d103-4dd3-bc12-cb271d631dfc</xr:ClassId><xr:ObjectId>00000000-0000-0000-0000-00000000001d</xr:ObjectId></xr:ContainedObject>
		</InternalInfo>
		<Properties>
			<ObjectBelonging>Adopted</ObjectBelonging>
			<Name>ТестРасширение</Name>
			<Synonym/>
			<Comment/>
			<ConfigurationExtensionPurpose>Customization</ConfigurationExtensionPurpose>
			<KeepMappingToExtendedConfigurationObjectsByIDs>true</KeepMappingToExtendedConfigurationObjectsByIDs>
			<NamePrefix>Тест_</NamePrefix>
			<ConfigurationExtensionCompatibilityMode>Version8_3_27</ConfigurationExtensionCompatibilityMode>
			<DefaultRunMode>ManagedApplication</DefaultRunMode>
			<UsePurposes>
				<v8:Value xsi:type="app:ApplicationUsePurpose">PlatformApplication</v8:Value>
			</UsePurposes>
			<ScriptVariant>Russian</ScriptVariant>
			<DefaultRoles/>
			<Vendor/>
			<Version/>
			<DefaultLanguage>Language.Русский</DefaultLanguage>
			<BriefInformation/>
			<DetailedInformation/>
			<Copyright/>
			<VendorInformationAddress/>
			<ConfigurationInformationAddress/>
			<InterfaceCompatibilityMode>TaxiEnableVersion8_2</InterfaceCompatibilityMode>
		</Properties>
		<ChildObjects>
			<Language>Русский</Language>
			<CommonModule>Тест_Первый</CommonModule>
			<CommonModule>Тест_Второй</CommonModule>
		</ChildObjects>
	</Configuration>
</MetaDataObject>"#,
    );
    write_bom(
        &root.join("Languages/Русский.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" version="2.20">
	<Language uuid="346ef0ea-cb5f-4784-b031-76a337a46494">
		<Properties>
			<ObjectBelonging>Adopted</ObjectBelonging>
			<Name>Русский</Name>
			<Comment/>
			<ExtendedConfigurationObject>346ef0ea-cb5f-4784-b031-76a337a46494</ExtendedConfigurationObject>
			<LanguageCode>ru</LanguageCode>
		</Properties>
	</Language>
</MetaDataObject>"#,
    );
    for (name, uuid) in [
        ("Тест_Первый", "554f39c6-e029-4ee0-8535-8c15291a6a3f"),
        ("Тест_Второй", "664f39c6-e029-4ee0-8535-8c15291a6a3f"),
    ] {
        write_bom(
            &root.join(format!("CommonModules/{name}.xml")),
            &format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" version="2.20">
	<CommonModule uuid="{uuid}">
		<Properties>
			<Name>{name}</Name>
			<Synonym/>
			<Comment/>
			<Global>false</Global>
			<ClientManagedApplication>false</ClientManagedApplication>
			<Server>true</Server>
			<ExternalConnection>false</ExternalConnection>
			<ClientOrdinaryApplication>false</ClientOrdinaryApplication>
			<ServerCall>false</ServerCall>
			<Privileged>false</Privileged>
			<ReturnValuesReuse>DontUse</ReturnValuesReuse>
		</Properties>
	</CommonModule>
</MetaDataObject>"#
            ),
        );
        write_bom(
            &root.join(format!("CommonModules/{name}/Ext/Module.bsl")),
            "Процедура П() КонецПроцедуры\n",
        );
    }
}

fn inflate_entry(cf_path: &Path, name: &str) -> String {
    let bytes = fs::read(cf_path).unwrap();
    let container = format15::parse(&bytes).unwrap();
    let elem = container
        .element(name)
        .unwrap_or_else(|| panic!("missing entry {name} in {}", cf_path.display()));
    let data = elem.data.as_deref().unwrap();
    let mut decoder = DeflateDecoder::new(data);
    let mut out = String::new();
    decoder.read_to_string(&mut out).unwrap();
    out
}

fn entry_names(cf_path: &Path) -> BTreeSet<String> {
    let bytes = fs::read(cf_path).unwrap();
    let container = format15::parse(&bytes).unwrap();
    container.elements.into_iter().map(|e| e.name).collect()
}

#[test]
fn partial_cf_compiles_selected_objects_with_full_uuid_resolution_and_merge_settings() {
    let temp = TempDir::new("cf");
    let src = temp.path().join("src");
    create_sample_config_tree(&src);

    let out_cf = temp.path().join("delta.cf");
    let merge_xml = temp.path().join("delta.merge.xml");
    let run = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--partial",
            "--platform",
            "8.5.1",
            "--files",
            "Documents/Поступление/Ext/ManagerModule.bsl",
            "--merge-settings",
            merge_xml.to_str().unwrap(),
            src.to_str().unwrap(),
            out_cf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let report: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["partial"], true);
    assert_eq!(report["revision"], "format15");
    assert!(report["merge_settings"].as_str().is_some());

    let names = entry_names(&out_cf);
    assert!(names.contains("root"));
    assert!(names.contains("version"));
    assert!(names.contains("versions"));
    assert!(names.contains(CFG_UUID));
    assert!(names.contains(LANG_UUID));
    assert!(names.contains(DOC_UUID));
    assert!(names.contains(&format!("{DOC_UUID}.2")));
    // Unselected objects are omitted from the partial CF.
    assert!(!names.contains(CAT_UUID));
    assert!(!names.contains(SUBSYS_UUID));
    assert!(!names.contains(ROLE_UUID));

    // Document descriptor still resolves CatalogRef.Номенклатура's real TypeId UUID.
    let doc_text = inflate_entry(&out_cf, DOC_UUID);
    assert!(
        doc_text.contains(CAT_REF_TYPE_UUID),
        "expected CatalogRef.Номенклатура TypeId {CAT_REF_TYPE_UUID} in document descriptor"
    );

    // Slim Configuration descriptor does not list unselected Catalog/Subsystem/Role.
    let cfg_text = inflate_entry(&out_cf, CFG_UUID);
    assert!(cfg_text.contains(DOC_UUID));
    assert!(cfg_text.contains(LANG_UUID));
    assert!(!cfg_text.contains(CAT_UUID));
    assert!(!cfg_text.contains(SUBSYS_UUID));
    assert!(!cfg_text.contains(ROLE_UUID));

    // MergeSettings.xml is created with safe deletion lock + implicit language DoNotMerge.
    let ms = fs::read_to_string(&merge_xml).unwrap();
    assert!(ms.contains("<Name>ТестКонф</Name>"));
    assert!(ms.contains("<AllowMainConfigurationObjectDeletion>false</AllowMainConfigurationObjectDeletion>"));
    assert!(ms.contains("fullNameInSecondConfiguration=\"Language.Русский\""));
    assert!(ms.contains("<MergeRule>DoNotMerge</MergeRule>"));
}

#[test]
fn partial_cf_supports_list_file_with_subsystem_and_role_cross_references() {
    let temp = TempDir::new("list-file");
    let src = temp.path().join("src");
    create_sample_config_tree(&src);

    let list = temp.path().join("changed.txt");
    write_bom(
        &list,
        "Subsystems/ОсновнойИнтерфейс.xml\r\nRoles/ТестРоль/Ext/Rights.xml\r\n",
    );
    let out_cf = temp.path().join("subsys-role.cf");
    let run = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--partial",
            "--platform",
            "8.5.1",
            "--list-file",
            list.to_str().unwrap(),
            src.to_str().unwrap(),
            out_cf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let names = entry_names(&out_cf);
    assert!(names.contains(SUBSYS_UUID));
    assert!(names.contains(ROLE_UUID));
    assert!(names.contains(&format!("{ROLE_UUID}.0")));
    assert!(!names.contains(CAT_UUID));
    assert!(!names.contains(DOC_UUID));

    // Both Subsystem.Content and Role.Rights preserve the real UUIDs of Catalog & Document.
    let subsys_text = inflate_entry(&out_cf, SUBSYS_UUID);
    assert!(subsys_text.contains(CAT_UUID));
    assert!(subsys_text.contains(DOC_UUID));
    let rights_text = inflate_entry(&out_cf, &format!("{ROLE_UUID}.0"));
    assert!(rights_text.contains(CAT_UUID));
}

#[test]
fn partial_cfe_compiles_only_selected_extension_module() {
    let temp = TempDir::new("cfe");
    let src = temp.path().join("ext_src");
    create_sample_extension_tree(&src);

    let out_cfe = temp.path().join("delta.cfe");
    let run = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--partial",
            "--platform",
            "8.3.27",
            "--files",
            "CommonModules/Тест_Первый/Ext/Module.bsl",
            src.to_str().unwrap(),
            out_cfe.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let names = entry_names(&out_cfe);
    assert!(names.contains("configinfo"));
    assert!(names.contains("554f39c6-e029-4ee0-8535-8c15291a6a3f"));
    assert!(names.contains("554f39c6-e029-4ee0-8535-8c15291a6a3f.0"));
    assert!(!names.contains("664f39c6-e029-4ee0-8535-8c15291a6a3f"));
}

#[test]
fn partial_flags_fail_closed_on_invalid_combinations() {
    let temp = TempDir::new("refuse");
    let src = temp.path().join("src");
    create_sample_config_tree(&src);

    // --files without --partial
    let out1 = temp.path().join("out1.cf");
    let r1 = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--files",
            "Documents/Поступление.xml",
            src.to_str().unwrap(),
            out1.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!r1.status.success());
    assert!(!out1.exists());

    // --partial without --files or --list-file
    let out2 = temp.path().join("out2.cf");
    let r2 = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--partial",
            src.to_str().unwrap(),
            out2.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!r2.status.success());
    assert!(!out2.exists());
}

#[test]
fn partial_cf_includes_only_touched_form_and_preserves_root_modules() {
    let temp = TempDir::new("multiform-root");
    let src = temp.path().join("src");
    create_sample_config_tree(&src);

    // Add non-empty root modules (must be compiled into delta.cf so 1C never
    // offers to wipe them even if MergeSettings.xml is not loaded).
    write_bom(
        &src.join("Ext/ManagedApplicationModule.bsl"),
        "Процедура ПриНачалеРаботыСистемы()\nКонецПроцедуры\n",
    );
    write_bom(
        &src.join("Ext/SessionModule.bsl"),
        "Процедура УстановкаПараметровСеанса(ТребуемыеПараметры)\nКонецПроцедуры\n",
    );

    // Add 3 forms to Catalog.Номенклатура: ФормаСписка, ФормаВыбора, ФормаЭлемента.
    let form_elem_uuid = "11111111-2222-4333-8444-555555555501";
    let form_list_uuid = "11111111-2222-4333-8444-555555555502";
    let form_choice_uuid = "11111111-2222-4333-8444-555555555503";

    let cat_path = src.join("Catalogs/Номенклатура.xml");
    let cat_xml = fs::read_to_string(&cat_path).unwrap();
    let cat_with_forms = cat_xml.replace(
        "<ChildObjects/>",
        "<ChildObjects>\r\n\t\t\t<Form>ФормаЭлемента</Form>\r\n\t\t\t<Form>ФормаСписка</Form>\r\n\t\t\t<Form>ФормаВыбора</Form>\r\n\t\t</ChildObjects>",
    );
    fs::write(&cat_path, cat_with_forms.as_bytes()).unwrap();

    for (name, uuid) in [
        ("ФормаЭлемента", form_elem_uuid),
        ("ФормаСписка", form_list_uuid),
        ("ФормаВыбора", form_choice_uuid),
    ] {
        write_bom(
            &src.join(format!("Catalogs/Номенклатура/Forms/{name}.xml")),
            &format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<MetaDataObject xmlns="http://v8.1c.ru/8.3/MDClasses" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
	<Form uuid="{uuid}">
		<Properties>
			<Name>{name}</Name>
			<Synonym/>
			<Comment/>
			<FormType>Managed</FormType>
			<IncludeHelpInContents>false</IncludeHelpInContents>
			<UsePurposes>
				<v8:Value xsi:type="app:ApplicationUsePurpose" xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">PlatformApplication</v8:Value>
			</UsePurposes>
			<ExtendedPresentation/>
			<Explanation/>
		</Properties>
	</Form>
</MetaDataObject>"#
            ),
        );
        write_bom(
            &src.join(format!("Catalogs/Номенклатура/Forms/{name}/Ext/Form.xml")),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
	<AutoCommandBar name="" id="-1"/>
	<Attributes>
		<Attribute name="Объект" id="1">
			<Type>
				<v8:Type>cfg:CatalogObject.Номенклатура</v8:Type>
			</Type>
			<MainAttribute>true</MainAttribute>
		</Attribute>
	</Attributes>
</Form>"#,
        );
        write_bom(
            &src.join(format!(
                "Catalogs/Номенклатура/Forms/{name}/Ext/Form/Module.bsl"
            )),
            &format!("// Модуль {name}\n"),
        );
    }

    let out_cf = temp.path().join("only-elem-form.cf");
    let merge_xml = temp.path().join("only-elem-form.merge.xml");
    let run = Command::new(env!("CARGO_BIN_EXE_ibcmd-bsl"))
        .args([
            "cf",
            "bootstrap",
            "--partial",
            "--platform",
            "8.5.1",
            "--files",
            "Catalogs/Номенклатура/Forms/ФормаЭлемента/Ext/Form/Module.bsl",
            "--merge-settings",
            merge_xml.to_str().unwrap(),
            src.to_str().unwrap(),
            out_cf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    let names = entry_names(&out_cf);
    // Only ФормаЭлемента is included; sibling ФормаСписка and ФормаВыбора are omitted.
    assert!(names.contains(form_elem_uuid));
    assert!(names.contains(&format!("{form_elem_uuid}.0")));
    assert!(!names.contains(form_list_uuid));
    assert!(!names.contains(&format!("{form_list_uuid}.0")));
    assert!(!names.contains(form_choice_uuid));
    assert!(!names.contains(&format!("{form_choice_uuid}.0")));

    // Catalog descriptor lists only ФормаЭлемента, not the untouched sibling forms.
    let cat_text = inflate_entry(&out_cf, CAT_UUID);
    assert!(cat_text.contains(form_elem_uuid));
    assert!(!cat_text.contains(form_list_uuid));
    assert!(!cat_text.contains(form_choice_uuid));

    // Root modules (ManagedApplicationModule + SessionModule) ARE present in delta.cf.
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("1afbcc4c-bc45-495a-89f2-fffc2fa464d1.")
                || n.starts_with("d61a603a-8288-4f55-aeff-e75a582e29c0.")
                || n.starts_with("70e1ebb4-79e3-40df-aee7-05d1b67677bb.")),
        "expected compiled root module rows in delta.cf, got: {names:?}"
    );

    // MergeSettings.xml protects Configuration properties AND scopes ФормаЭлемента to FormModule only.
    let ms = fs::read_to_string(&merge_xml).unwrap();
    assert!(ms.contains("<Configuration>"));
    assert!(ms.contains("<Property name=\"ManagedApplicationModule\">"));
    assert!(ms.contains("<Property name=\"DefaultRoles\">"));
    assert!(ms.contains("fullName=\"Catalog.Номенклатура.Form.ФормаЭлемента\""));
    assert!(ms.contains("<FormModule>\r\n\t\t\t\t\t\t<MergeRule>GetFromSecondConfiguration</MergeRule>"));
}
